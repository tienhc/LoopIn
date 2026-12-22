use crate::{
    db::{media, Database},
    model::{ErrorKey, Result},
    recording,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::io::AsyncWriteExt;
use url::Url;

const ENDPOINT: &str =
    "https://github.com/tienhc/LoopIn/releases/latest/download/latest-native.json";
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEZCMkZBOUQ1RjZCNzFBOUEKUldTYUdyZjIxYWt2KzQ0cjZUQmwrYUZnUXduaHZjaFNTUWRVWEtqcFZNR1hPQ2U0MVJ3bEVkcXYK";
const MAX_MANIFEST: usize = 256 * 1024;
const MAX_UPDATE: u64 = 512 * 1024 * 1024;
pub const INSTALLING: u64 = 101;

#[derive(Debug, Clone)]
pub struct Update {
    pub version: String,
    platform: Platform,
}

#[derive(Debug, Clone, Deserialize)]
struct Platform {
    url: String,
    signature: String,
    format: Format,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Format {
    Nsis,
    App,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    platforms: HashMap<String, Platform>,
}

#[derive(Debug, Clone)]
pub enum Check {
    UpToDate,
    NoRelease,
    Available(Update),
}

fn platform() -> (&'static str, Format) {
    #[cfg(windows)]
    {
        (
            if cfg!(target_arch = "aarch64") {
                "windows-aarch64"
            } else {
                "windows-x86_64"
            },
            Format::Nsis,
        )
    }
    #[cfg(target_os = "macos")]
    {
        (
            if cfg!(target_arch = "aarch64") {
                "darwin-aarch64"
            } else {
                "darwin-x86_64"
            },
            Format::App,
        )
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        ("unsupported", Format::App)
    }
}

fn parse_manifest(bytes: &[u8], current: &str, target: &str, format: Format) -> Result<Check> {
    let manifest: Manifest =
        serde_json::from_slice(bytes).map_err(|_| ErrorKey::InvalidResponse)?;
    let version = Version::parse(manifest.version.trim_start_matches('v'))
        .map_err(|_| ErrorKey::InvalidResponse)?;
    let current = Version::parse(current).map_err(|_| ErrorKey::Internal)?;
    if version <= current {
        return Ok(Check::UpToDate);
    }
    let platform = manifest.platforms.get(target).ok_or(ErrorKey::NotFound)?;
    let url = Url::parse(&platform.url).map_err(|_| ErrorKey::InvalidResponse)?;
    if platform.format != format
        || url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || !url.path().starts_with("/tienhc/LoopIn/releases/download/")
        || platform.signature.is_empty()
    {
        return Err(ErrorKey::InvalidResponse.into());
    }
    // Validate the signature envelope and key ID before a download begins.
    let key = public_key()?;
    let sig = signature(&platform.signature)?;
    key.verify_stream(&sig)
        .map_err(|_| ErrorKey::InvalidResponse)?;
    if format == Format::Nsis {
        let filename = url
            .path_segments()
            .and_then(|mut parts| parts.next_back())
            .ok_or(ErrorKey::InvalidResponse)?;
        let signed_name = sig
            .trusted_comment()
            .split('\t')
            .find_map(|part| part.strip_prefix("file:"));
        if signed_name != Some(filename) || !filename.contains(&format!("_{version}_")) {
            return Err(ErrorKey::InvalidResponse.into());
        }
    }
    Ok(Check::Available(Update {
        version: version.to_string(),
        platform: platform.clone(),
    }))
}

fn client(timeout: Duration) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .build()
        .map_err(|_| ErrorKey::Network.into())
}

pub async fn check(current: String) -> Result<Check> {
    let mut response = client(Duration::from_secs(30))?
        .get(ENDPOINT)
        .send()
        .await
        .map_err(|_| ErrorKey::Network)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Check::NoRelease);
    }
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(Check::UpToDate);
    }
    response = response.error_for_status().map_err(|_| ErrorKey::Network)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ErrorKey::Network)? {
        if bytes.len().saturating_add(chunk.len()) > MAX_MANIFEST {
            return Err(ErrorKey::InvalidResponse.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let (target, format) = platform();
    parse_manifest(&bytes, &current, target, format)
}

fn decode_envelope(value: &str) -> Result<String> {
    let bytes = STANDARD
        .decode(value.trim())
        .map_err(|_| ErrorKey::InvalidResponse)?;
    String::from_utf8(bytes).map_err(|_| ErrorKey::InvalidResponse.into())
}
fn public_key() -> Result<PublicKey> {
    PublicKey::decode(&decode_envelope(PUBLIC_KEY)?).map_err(|_| ErrorKey::InvalidResponse.into())
}
fn signature(value: &str) -> Result<Signature> {
    Signature::decode(&decode_envelope(value)?).map_err(|_| ErrorKey::InvalidResponse.into())
}
fn verify_file(path: &Path, nonce: &str) -> Result<()> {
    let key = public_key()?;
    let sig = signature(nonce)?;
    let mut verifier = key
        .verify_stream(&sig)
        .map_err(|_| ErrorKey::InvalidResponse)?;
    let mut file = File::open(path).map_err(|_| ErrorKey::DiskIo)?;
    let mut buffer = vec![0; 64 * 1024];
    let mut length = 0_u64;
    loop {
        let count = file.read(&mut buffer).map_err(|_| ErrorKey::DiskIo)?;
        if count == 0 {
            break;
        }
        length = length.saturating_add(count as u64);
        if length > MAX_UPDATE {
            return Err(ErrorKey::LimitExceeded.into());
        }
        verifier.update(&buffer[..count]);
    }
    verifier
        .finalize()
        .map_err(|_| ErrorKey::InvalidResponse.into())
}

async fn download(db: Database, update: &Update, progress: Arc<AtomicU64>) -> Result<PathBuf> {
    let root = db.data_dir().join("updates");
    let root = recording::worker(move || {
        fs::create_dir_all(&root).map_err(|_| ErrorKey::DiskIo)?;
        media::checked_root(&root).map_err(|_| ErrorKey::DiskIo.into())
    })
    .await?;
    let tmp = tempfile::NamedTempFile::new_in(&root).map_err(|_| ErrorKey::DiskIo)?;
    let mut output = tokio::fs::File::from_std(tmp.reopen().map_err(|_| ErrorKey::DiskIo)?);
    let key = public_key()?;
    let sig = signature(&update.platform.signature)?;
    let mut verifier = key
        .verify_stream(&sig)
        .map_err(|_| ErrorKey::InvalidResponse)?;
    let mut response = client(Duration::from_secs(900))?
        .get(update.platform.url.clone())
        .send()
        .await
        .map_err(|_| ErrorKey::Network)?
        .error_for_status()
        .map_err(|_| ErrorKey::Network)?;
    let expected = response.content_length();
    if expected.is_some_and(|bytes| bytes > MAX_UPDATE) {
        return Err(ErrorKey::LimitExceeded.into());
    }
    let mut bytes = 0_u64;
    while let Some(chunk) = response.chunk().await.map_err(|_| ErrorKey::Network)? {
        bytes = bytes.saturating_add(chunk.len() as u64);
        if bytes > MAX_UPDATE {
            return Err(ErrorKey::LimitExceeded.into());
        }
        verifier.update(&chunk);
        output
            .write_all(&chunk)
            .await
            .map_err(|_| ErrorKey::DiskIo)?;
        if let Some(total) = expected.filter(|&total| total > 0) {
            progress.store(
                (bytes.saturating_mul(100) / total).min(100),
                Ordering::Release,
            );
        }
    }
    verifier.finalize().map_err(|_| ErrorKey::InvalidResponse)?;
    output.sync_all().await.map_err(|_| ErrorKey::DiskIo)?;
    drop(output);
    let extension = if update.platform.format == Format::Nsis {
        "exe"
    } else {
        "tar.gz"
    };
    let path = root.join(format!(
        "loopin-update-{}.{extension}",
        uuid::Uuid::new_v4()
    ));
    recording::worker(move || {
        tmp.persist_noclobber(&path).map_err(|_| ErrorKey::DiskIo)?;
        Ok(path)
    })
    .await
}

pub async fn download_and_install(
    db: Database,
    update: Update,
    progress: Arc<AtomicU64>,
) -> Result<()> {
    let path = download(db.clone(), &update, progress.clone()).await?;
    progress.store(INSTALLING, Ordering::Release);
    recording::worker(move || {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(ErrorKey::InvalidInput)?;
        let checked = media::checked_path(&db.data_dir().join("updates"), name)
            .map_err(|_| ErrorKey::DiskIo)?;
        verify_file(&checked, &update.platform.signature)?;
        install(&checked, &update.version)
    })
    .await
}

#[cfg(windows)]
fn install(path: &Path, _version: &str) -> Result<()> {
    // These are the passive/restart flags supported by the NSIS template
    // used for LoopIn updates. Launch only after the signature is verified.
    std::process::Command::new(path)
        .args(["/P", "/R"])
        .spawn()
        .map_err(|_| ErrorKey::DiskIo)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn install(path: &Path, version: &str) -> Result<()> {
    archive::install_app(path, version)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn install(_: &Path, _: &str) -> Result<()> {
    Err(ErrorKey::PermissionDenied.into())
}

#[cfg(any(target_os = "macos", test))]
mod archive;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parity_and_unsigned_updates_are_rejected() {
        let old = br#"{"version":"v0.3.0","platforms":{}}"#;
        assert!(matches!(
            parse_manifest(old, "0.3.0", "windows-x86_64", Format::Nsis).unwrap(),
            Check::UpToDate
        ));
        let unsigned = br#"{"version":"0.4.0","platforms":{"windows-x86_64":{"url":"https://github.com/tienhc/LoopIn/releases/download/v0.4.0/LoopIn.exe","signature":"","format":"nsis"}}}"#;
        assert!(parse_manifest(unsigned, "0.3.0", "windows-x86_64", Format::Nsis).is_err());
        assert!(public_key().is_ok());
    }

    #[test]
    #[ignore = "requires a release artifact signed by the existing LoopIn key"]
    fn verifies_signed_release_fixture() {
        let path = PathBuf::from(std::env::var_os("LOOPIN_UPDATE_TEST_ARTIFACT").unwrap());
        let signature = fs::read_to_string(format!("{}.sig", path.display())).unwrap();
        verify_file(&path, &signature).unwrap();
    }
}
