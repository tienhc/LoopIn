use crate::model::{ErrorKey, Result};
use flate2::read::GzDecoder;
use std::{
    fs::{self, File},
    path::{Component, Path, PathBuf},
};

const MAX_EXPANDED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;
const BUNDLE: &str = "LoopIn.app";

fn bundle_entry(path: &Path) -> bool {
    let mut parts = path.components().filter(|part| *part != Component::CurDir);
    matches!(parts.next(), Some(Component::Normal(name)) if name == BUNDLE)
        && parts.all(|part| matches!(part, Component::Normal(_)))
}

fn link_inside_bundle(entry: &Path, target: &Path, hard_link: bool) -> bool {
    if hard_link {
        return bundle_entry(target);
    }
    let mut depth = entry.parent().map_or(0, |parent| {
        parent
            .components()
            .filter(|part| matches!(part, Component::Normal(_)))
            .count()
    });
    for part in target.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(_) => depth += 1,
            Component::ParentDir if depth > 1 => depth -= 1,
            _ => return false,
        }
    }
    depth > 0
}

fn extract_bundle(archive: &Path, destination: &Path) -> Result<PathBuf> {
    let file = File::open(archive).map_err(|_| ErrorKey::DiskIo)?;
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    archive.set_preserve_permissions(true);
    let mut expanded = 0_u64;
    for (index, entry) in archive
        .entries()
        .map_err(|_| ErrorKey::InvalidResponse)?
        .enumerate()
    {
        if index >= MAX_ENTRIES {
            return Err(ErrorKey::LimitExceeded.into());
        }
        let mut entry = entry.map_err(|_| ErrorKey::InvalidResponse)?;
        let name = entry
            .path()
            .map_err(|_| ErrorKey::InvalidResponse)?
            .into_owned();
        if !bundle_entry(&name) {
            return Err(ErrorKey::InvalidResponse.into());
        }
        let kind = entry.header().entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            let target = entry
                .link_name()
                .map_err(|_| ErrorKey::InvalidResponse)?
                .ok_or(ErrorKey::InvalidResponse)?;
            if !link_inside_bundle(&name, &target, kind.is_hard_link()) {
                return Err(ErrorKey::InvalidResponse.into());
            }
        } else if !(kind.is_file() || kind.is_dir()) {
            return Err(ErrorKey::InvalidResponse.into());
        }
        expanded = expanded.saturating_add(entry.size());
        if expanded > MAX_EXPANDED {
            return Err(ErrorKey::LimitExceeded.into());
        }
        if !entry.unpack_in(destination).map_err(|_| ErrorKey::DiskIo)? {
            return Err(ErrorKey::InvalidResponse.into());
        }
    }
    let bundle = destination.join(BUNDLE);
    if !bundle.join("Contents/MacOS/loopin").is_file()
        || !bundle.join("Contents/Info.plist").is_file()
    {
        return Err(ErrorKey::InvalidResponse.into());
    }
    Ok(bundle)
}

#[cfg(target_os = "macos")]
fn plist_value(bundle: &Path, key: &str) -> Option<String> {
    let plist = bundle.join("Contents/Info.plist");
    std::process::Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", &format!("Print :{key}")])
        .arg(plist)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(target_os = "macos")]
pub fn install_app(archive: &Path, version: &str) -> Result<()> {
    // Only an actual installed LoopIn application bundle can be replaced.
    let executable = std::env::current_exe().map_err(|_| ErrorKey::DiskIo)?;
    let bundle = executable
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .filter(|bundle| bundle.extension().is_some_and(|ext| ext == "app"))
        .ok_or(ErrorKey::PermissionDenied)?;
    if plist_value(bundle, "CFBundleIdentifier").as_deref() != Some("com.loopin.app") {
        return Err(ErrorKey::PermissionDenied.into());
    }
    let parent = bundle.parent().ok_or(ErrorKey::PermissionDenied)?;
    let staging = tempfile::Builder::new()
        .prefix(".loopin-update-")
        .tempdir_in(parent)
        .map_err(|_| ErrorKey::PermissionDenied)?;
    let replacement = extract_bundle(archive, staging.path())?;
    if plist_value(&replacement, "CFBundleIdentifier").as_deref() != Some("com.loopin.app")
        || plist_value(&replacement, "CFBundleShortVersionString").as_deref() != Some(version)
    {
        return Err(ErrorKey::InvalidResponse.into());
    }
    let signature = std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&replacement)
        .output()
        .map_err(|_| ErrorKey::DiskIo)?;
    if !signature.status.success() {
        return Err(ErrorKey::InvalidResponse.into());
    }

    let backup = staging.path().join("previous.app");
    fs::rename(bundle, &backup).map_err(|_| ErrorKey::PermissionDenied)?;
    if fs::rename(&replacement, bundle).is_err() {
        // Retain the original bundle if rollback itself is blocked by the OS.
        if fs::rename(&backup, bundle).is_err() {
            let _ = staging.keep();
        }
        return Err(ErrorKey::DiskIo.into());
    }

    // LaunchServices opens the new app only after the previous process has
    // exited and released its local-data lock. The path is a separate shell
    // argument, never part of the script text.
    let launched = std::process::Command::new("/bin/sh")
        .arg("-c").arg("i=0; while kill -0 \"$1\" 2>/dev/null && [ \"$i\" -lt 150 ]; do sleep 0.2; i=$((i+1)); done; if ! kill -0 \"$1\" 2>/dev/null; then exec /usr/bin/open -n \"$2\"; fi")
        .arg("loopin-relaunch").arg(std::process::id().to_string()).arg(bundle).spawn();
    if launched.is_err() {
        let restored = fs::rename(bundle, &replacement).and_then(|_| fs::rename(&backup, bundle));
        if restored.is_err() {
            let _ = staging.keep();
        }
        return Err(ErrorKey::DiskIo.into());
    }
    // Drop the staging directory only after successful replacement and
    // scheduling of the restart. Application data is outside this bundle.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_paths_stay_within_the_application_bundle() {
        assert!(bundle_entry(Path::new("LoopIn.app/Contents/MacOS/loopin")));
        assert!(!bundle_entry(Path::new("LoopIn.app/../other")));
        assert!(!bundle_entry(Path::new("other.app/Contents/MacOS/loopin")));
        assert!(link_inside_bundle(
            Path::new("LoopIn.app/Contents/Frameworks/Link"),
            Path::new("../MacOS/loopin"),
            false
        ));
        assert!(!link_inside_bundle(
            Path::new("LoopIn.app/Contents/Link"),
            Path::new("../../outside"),
            false
        ));
        assert!(!link_inside_bundle(
            Path::new("LoopIn.app/Link"),
            Path::new("/outside"),
            false
        ));
    }

    #[test]
    fn archive_extracts_a_complete_fixture() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("fixture.tar.gz");
        let file = File::create(&archive).unwrap();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            file,
            flate2::Compression::fast(),
        ));
        for name in [
            "LoopIn.app/Contents/MacOS/loopin",
            "LoopIn.app/Contents/Info.plist",
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(7);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(&mut header, name, &b"fixture"[..]).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        let extracted = dir.path().join("extracted");
        fs::create_dir(&extracted).unwrap();
        let bundle = extract_bundle(&archive, &extracted).unwrap();
        assert_eq!(
            fs::read(bundle.join("Contents/MacOS/loopin")).unwrap(),
            b"fixture"
        );
    }
}
