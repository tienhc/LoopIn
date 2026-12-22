use crate::model::{ErrorKey, Result};
use std::{
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 360;
pub const FRAME_MS: u64 = 100;

pub fn ffmpeg() -> Result<Command> {
    let mut command = helper("ffmpeg", "LOOPIN_FFMPEG")?;
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    Ok(command)
}

pub(crate) fn helper(name: &str, test_variable: &str) -> Result<Command> {
    let executable = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    let mut candidates = Vec::new();
    if cfg!(debug_assertions) {
        if let Some(path) = std::env::var_os(test_variable) {
            candidates.push(PathBuf::from(path));
        }
    }
    if let Ok(app) = std::env::current_exe() {
        if let Some(dir) = app.parent() {
            candidates.push(dir.join("media-tools").join(&executable));
            if let Some(contents) = dir.parent() {
                candidates.push(
                    contents
                        .join("Resources")
                        .join("media-tools")
                        .join(&executable),
                );
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(
            std::env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(&executable)),
        );
    }
    let path = candidates
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
        .ok_or(ErrorKey::UnsupportedMedia)?;
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command.stdin(Stdio::null()).stderr(Stdio::null());
    Ok(command)
}

// A child is always reaped, including on a seek, failed startup or closed meeting.
pub struct Process(pub Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub struct Video {
    process: Process,
    frames: Receiver<Vec<u8>>,

    next_ms: u64,
}

impl Video {
    pub fn open(path: &Path, position: u64) -> Result<Self> {
        let mut command = ffmpeg()?;
        let mut process = Process(command
            .args(["-protocol_whitelist", "file,pipe"])
            .args(["-ss", &format!("{:.3}", position as f64 / 1000.0), "-i"])
            .arg(path)
            .args(["-map", "0:v:0", "-an", "-sn", "-dn", "-vf",
                "scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:(ow-iw)/2:(oh-ih)/2,fps=10",
                "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
            .stdout(Stdio::piped()).spawn().map_err(|_| ErrorKey::UnsupportedMedia)?);
        let mut stdout = process.0.stdout.take().ok_or(ErrorKey::Internal)?;
        let (send, frames) = mpsc::sync_channel(2);
        thread::Builder::new()
            .name("loopin-video-frames".into())
            .spawn(move || loop {
                let mut pixels = vec![0; (WIDTH * HEIGHT * 4) as usize];
                match stdout.read_exact(&mut pixels) {
                    Ok(()) => {
                        if send.send(pixels).is_err() {
                            break;
                        }
                    }
                    Err(ref error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
                    Err(_) => break,
                }
            })
            .map_err(|_| ErrorKey::Internal)?;
        Ok(Self {
            process,
            frames,
            next_ms: position,
        })
    }

    pub fn frame_at(&mut self, position: u64) -> Result<Option<Frame>> {
        let mut newest = None;
        // Decode ahead by at most two frames; use only the newest frame at the playhead.
        for _ in 0..8 {
            if self.next_ms > position {
                break;
            }
            let pixels = match self.frames.try_recv() {
                Ok(pixels) => pixels,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self
                        .process
                        .0
                        .try_wait()
                        .map_err(|_| ErrorKey::UnsupportedMedia)?
                        .is_some_and(|status| !status.success())
                    {
                        return Err(ErrorKey::UnsupportedMedia.into());
                    }
                    break;
                }
            };
            self.next_ms = self.next_ms.saturating_add(FRAME_MS);
            newest = Some(pixels);
        }
        Ok(newest.map(|pixels| Frame {
            width: WIDTH,
            height: HEIGHT,
            pixels,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait_frame(video: &mut Video, position: u64) -> Frame {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(frame) = video.frame_at(position).unwrap() {
                return frame;
            }
            assert!(Instant::now() < deadline, "decoder did not deliver a frame");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "requires an FFmpeg executable with VP8 and Opus"]
    fn decodes_video_audio_and_seeks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.webm");
        assert!(ffmpeg()
            .unwrap()
            .args([
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=10:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libvpx",
                "-c:a",
                "libopus",
                "-shortest",
                "-f",
                "webm"
            ])
            .arg(&path)
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success());
        let audio = dir.path().join("audio.wav");
        assert!(decode_audio(&path, &audio, || false).unwrap());
        assert!(audio.metadata().unwrap().len() > 44);
        let mut decoder = Video::open(&path, 0).unwrap();
        let first = wait_frame(&mut decoder, 0);
        assert_eq!(first.pixels.len(), (WIDTH * HEIGHT * 4) as usize);
        let mut sought = Video::open(&path, 1000).unwrap();
        let later = wait_frame(&mut sought, 1000);
        assert_ne!(first.pixels, later.pixels);
    }
}

pub fn decode_audio(path: &Path, target: &Path, cancelled: impl Fn() -> bool) -> Result<bool> {
    // FFmpeg distinguishes a video without an audio track from a decode
    // failure. Keep diagnostics private and read only a bounded prefix.
    let mut diagnostics = tempfile::tempfile().map_err(|_| ErrorKey::DiskIo)?;
    let stderr = diagnostics.try_clone().map_err(|_| ErrorKey::DiskIo)?;
    let mut process = Process(
        ffmpeg()?
            .args(["-protocol_whitelist", "file,pipe"])
            .arg("-i")
            .arg(path)
            .args([
                "-map",
                "0:a:0",
                "-vn",
                "-sn",
                "-dn",
                "-ac",
                "2",
                "-ar",
                "48000",
                "-c:a",
                "pcm_s16le",
                "-f",
                "wav",
                "-y",
            ])
            .arg(target)
            .stdout(Stdio::null())
            .stderr(Stdio::from(stderr))
            .spawn()
            .map_err(|_| ErrorKey::UnsupportedMedia)?,
    );
    loop {
        if cancelled() {
            return Err(ErrorKey::Cancelled.into());
        }
        if let Some(status) = process
            .0
            .try_wait()
            .map_err(|_| ErrorKey::UnsupportedMedia)?
        {
            if status.success() {
                return Ok(true);
            }
            diagnostics
                .seek(SeekFrom::Start(0))
                .map_err(|_| ErrorKey::DiskIo)?;
            let mut bytes = Vec::new();
            diagnostics
                .take(4096)
                .read_to_end(&mut bytes)
                .map_err(|_| ErrorKey::DiskIo)?;
            if String::from_utf8_lossy(&bytes).contains("matches no streams") {
                return Ok(false);
            }
            return Err(ErrorKey::UnsupportedMedia.into());
        }
        thread::sleep(std::time::Duration::from_millis(50));
    }
}
