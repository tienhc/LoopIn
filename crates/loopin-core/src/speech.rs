use crate::{
    db::{media, Database},
    model::*,
    playback::video::{helper, Process},
    recording,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::AsyncWriteExt;

const MODEL_NAME: &str = "ggml-tiny.bin";
const MODEL_BYTES: u64 = 77_691_713;
const MODEL_HASH: &str = "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21";
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin";

fn model_dir(db: &Database) -> PathBuf {
    db.data_dir().join("speech-models")
}

pub fn helper_available() -> bool {
    helper("whisper-cli", "LOOPIN_WHISPER").is_ok()
}

fn verify_model(path: &Path) -> Result<bool> {
    let mut file = File::open(path).map_err(|_| ErrorKey::DiskIo)?;
    if file.metadata().map_err(|_| ErrorKey::DiskIo)?.len() != MODEL_BYTES {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let bytes = file.read(&mut buffer).map_err(|_| ErrorKey::DiskIo)?;
        if bytes == 0 {
            break;
        }
        hash.update(&buffer[..bytes]);
    }
    Ok(format!("{:x}", hash.finalize()) == MODEL_HASH)
}

pub fn model_ready(db: &Database) -> bool {
    media::checked_path(&model_dir(db), MODEL_NAME)
        .ok()
        .is_some_and(|path| verify_model(&path).unwrap_or(false))
}

pub async fn download_model(db: Database) -> Result<()> {
    let root = model_dir(&db);
    let root = recording::worker(move || {
        fs::create_dir_all(&root).map_err(|_| ErrorKey::DiskIo)?;
        media::checked_root(&root).map_err(|_| ErrorKey::DiskIo.into())
    })
    .await?;
    let existing = root.join(MODEL_NAME);
    if existing.exists() {
        let good = recording::worker({
            let root = root.clone();
            move || {
                let checked =
                    media::checked_path(&root, MODEL_NAME).map_err(|_| ErrorKey::DiskIo)?;
                verify_model(&checked)
            }
        })
        .await?;
        if good {
            return Ok(());
        }
    }
    let tmp = tempfile::NamedTempFile::new_in(&root).map_err(|_| ErrorKey::DiskIo)?;
    let mut output = tokio::fs::File::from_std(tmp.reopen().map_err(|_| ErrorKey::DiskIo)?);
    let client = reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|_| ErrorKey::Network)?;
    let mut response = client
        .get(MODEL_URL)
        .send()
        .await
        .map_err(|_| ErrorKey::Network)?
        .error_for_status()
        .map_err(|_| ErrorKey::Network)?;
    if response
        .content_length()
        .is_some_and(|bytes| bytes != MODEL_BYTES)
    {
        return Err(ErrorKey::InvalidResponse.into());
    }
    let mut bytes = 0_u64;
    let mut hash = Sha256::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ErrorKey::Network)? {
        bytes = bytes.saturating_add(chunk.len() as u64);
        if bytes > MODEL_BYTES {
            return Err(ErrorKey::InvalidResponse.into());
        }
        hash.update(&chunk);
        output
            .write_all(&chunk)
            .await
            .map_err(|_| ErrorKey::DiskIo)?;
    }
    if bytes != MODEL_BYTES || format!("{:x}", hash.finalize()) != MODEL_HASH {
        return Err(ErrorKey::InvalidResponse.into());
    }
    output.sync_all().await.map_err(|_| ErrorKey::DiskIo)?;
    drop(output);
    recording::worker(move || {
        if existing.exists() {
            let path = media::checked_path(&root, MODEL_NAME).map_err(|_| ErrorKey::DiskIo)?;
            if verify_model(&path)? {
                return Ok(());
            }
        }
        tmp.persist(existing).map_err(|_| ErrorKey::DiskIo)?;
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
struct SpeechOutput {
    transcription: Vec<SpeechSegment>,
}

#[derive(Deserialize)]
struct SpeechSegment {
    offsets: Offsets,
    text: String,
}

#[derive(Deserialize)]
struct Offsets {
    from: u64,
    to: u64,
}

fn run_recognition(
    model: &Path,
    wav: &[u8],
    language: SpokenLanguage,
    start: u64,
    end: u64,
    session: &str,
) -> Result<Vec<LiveSegmentInput>> {
    let directory = tempfile::tempdir().map_err(|_| ErrorKey::DiskIo)?;
    let input = directory.path().join("audio.wav");
    let output = directory.path().join("transcript");
    // The upstream Windows CLI receives narrow path arguments. Relative
    // ASCII names within a Unicode working directory keep Vietnamese and
    // Japanese user profile paths working. A hard link avoids copying the
    // model for each chunk when both files are on the same volume.
    let local_model = directory.path().join(MODEL_NAME);
    if fs::hard_link(model, &local_model).is_err() {
        fs::copy(model, &local_model).map_err(|_| ErrorKey::DiskIo)?;
    }
    let mut file = File::create(&input).map_err(|_| ErrorKey::DiskIo)?;
    file.write_all(wav).map_err(|_| ErrorKey::DiskIo)?;
    drop(file);
    let (code, language) = match language {
        SpokenLanguage::ViVn => ("vi", UiLanguage::Vi),
        SpokenLanguage::EnUs => ("en", UiLanguage::En),
        SpokenLanguage::JaJp => ("ja", UiLanguage::Ja),
    };
    let threads = std::thread::available_parallelism()
        .map_or(1, |count| count.get().min(4))
        .to_string();
    let mut process = Process(
        helper("whisper-cli", "LOOPIN_WHISPER")?
            .current_dir(directory.path())
            .arg("-m")
            .arg(MODEL_NAME)
            .arg("-f")
            .arg("audio.wav")
            .args(["-l", code, "-t", &threads, "-ng", "-oj", "-np", "-of"])
            .arg("transcript")
            .stdout(Stdio::null())
            .spawn()
            .map_err(|_| ErrorKey::CaptureUnavailable)?,
    );
    // A broken or incompatible helper must not leave an indefinitely pending UI task.
    let deadline = std::time::Instant::now() + Duration::from_secs(90);
    loop {
        if let Some(status) = process
            .0
            .try_wait()
            .map_err(|_| ErrorKey::CaptureInterrupted)?
        {
            if !status.success() {
                return Err(ErrorKey::CaptureInterrupted.into());
            }
            break;
        }
        if std::time::Instant::now() >= deadline {
            return Err(ErrorKey::Timeout.into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let file = File::open(output.with_extension("json")).map_err(|_| ErrorKey::InvalidResponse)?;
    let mut bytes = Vec::new();
    file.take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ErrorKey::DiskIo)?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(ErrorKey::InvalidResponse.into());
    }
    let parsed: SpeechOutput =
        serde_json::from_slice(&bytes).map_err(|_| ErrorKey::InvalidResponse)?;
    Ok(parsed
        .transcription
        .into_iter()
        .filter_map(|segment| {
            let text = segment.text.trim().to_owned();
            let start_ms = start.saturating_add(segment.offsets.from).min(end);
            let end_ms = start.saturating_add(segment.offsets.to).min(end);
            if text.is_empty() || end_ms <= start_ms {
                return None;
            }
            Some(LiveSegmentInput {
                id: uuid::Uuid::new_v4().to_string(),
                start_ms,
                end_ms,
                text,
                language,
                recording_id: Some(session.to_owned()),
                translated_text: None,
            })
        })
        .collect())
}

pub fn transcribe_live(
    db: &Database,
    meeting: &str,
    session: &str,
    from: u64,
    language: SpokenLanguage,
) -> Result<(u64, Vec<LiveSegmentInput>)> {
    let model = media::checked_path(&model_dir(db), MODEL_NAME).map_err(|_| ErrorKey::NotFound)?;
    if model.metadata().map_err(|_| ErrorKey::DiskIo)?.len() != MODEL_BYTES {
        return Err(ErrorKey::InvalidInput.into());
    }
    match recording::read_wasapi_live_wav(db, meeting, session, from, 4500, 15_000)? {
        None => Ok((from, vec![])),
        Some((wav, _, end)) if wav.is_empty() => Ok((end, vec![])),
        Some((wav, start, end)) => Ok((
            end,
            run_recognition(&model, &wav, language, start, end, session)?,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires whisper-cli, the multilingual tiny model and a spoken WAV fixture"]
    fn recognizes_a_local_audio_fixture() {
        let model = PathBuf::from(std::env::var_os("LOOPIN_SPEECH_TEST_MODEL").unwrap());
        assert!(verify_model(&model).unwrap());
        let wav = fs::read(std::env::var_os("LOOPIN_SPEECH_TEST_WAV").unwrap()).unwrap();
        let session = uuid::Uuid::new_v4().to_string();
        let segments =
            run_recognition(&model, &wav, SpokenLanguage::EnUs, 1000, 16000, &session).unwrap();
        assert!(!segments.is_empty());
        assert!(segments
            .iter()
            .any(|segment| segment.text.to_lowercase().contains("country")));
        assert!(segments
            .iter()
            .all(|segment| segment.start_ms >= 1000 && segment.end_ms <= 16000));
    }
}
