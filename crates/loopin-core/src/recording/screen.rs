use super::{containers, disk, screen_name, Journal, RecoveryEntry};
use crate::{
    db::{media, Database},
    model::*,
    playback::{
        video::{ffmpeg, Process},
        Frame,
    },
};
use image::{imageops, RgbaImage};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Display,
    Window,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: u64,
    pub title: String,
    pub kind: SourceKind,
}

#[cfg(target_os = "macos")]
#[path = "screen/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "screen/windows.rs"]
mod platform;

pub use platform::sources;
use platform::Capture;

#[derive(Default)]
struct FrameState {
    latest: Option<RgbaImage>,
    ended: bool,
}

/// Native frame callbacks replace a single slot. The encoder owns its copy,
/// so compositor callbacks never wait on disk or FFmpeg.
#[derive(Default)]
struct Frames {
    state: Mutex<FrameState>,
    available: std::sync::Condvar,
}

impl Frames {
    fn put(&self, frame: RgbaImage) {
        if let Ok(mut state) = self.state.lock() {
            state.latest = Some(frame);
            self.available.notify_one();
        }
    }

    fn end(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.ended = true;
            self.available.notify_all();
        }
    }

    fn take(&self, first: bool) -> Result<Option<RgbaImage>> {
        let mut state = self.state.lock().map_err(|_| ErrorKey::Internal)?;
        if first {
            state = self
                .available
                .wait_timeout_while(state, Duration::from_secs(4), |state| {
                    state.latest.is_none() && !state.ended
                })
                .map_err(|_| ErrorKey::Internal)?
                .0;
        }
        if state.ended || (first && state.latest.is_none()) {
            return Err(ErrorKey::CaptureInterrupted.into());
        }
        Ok(state.latest.take())
    }
}
fn fit(frame: &RgbaImage) -> RgbaImage {
    let scale = (WIDTH as f64 / frame.width().max(1) as f64)
        .min(HEIGHT as f64 / frame.height().max(1) as f64);
    let width = ((frame.width() as f64 * scale).round() as u32).clamp(1, WIDTH);
    let height = ((frame.height() as f64 * scale).round() as u32).clamp(1, HEIGHT);
    let resized = imageops::resize(frame, width, height, imageops::FilterType::Triangle);
    let mut letterbox = RgbaImage::from_pixel(WIDTH, HEIGHT, image::Rgba([0, 0, 0, 255]));
    imageops::overlay(
        &mut letterbox,
        &resized,
        ((WIDTH - width) / 2).into(),
        ((HEIGHT - height) / 2).into(),
    );
    letterbox
}

fn write_due(input: &mut impl Write, frame: &RgbaImage, next: &mut Instant) -> Result<()> {
    let now = Instant::now();
    if now < *next {
        return Ok(());
    }
    let due = now.duration_since(*next).as_nanos() / PERIOD.as_nanos() + 1;
    if due > 180 {
        return Err(ErrorKey::CaptureInterrupted.into());
    }
    for _ in 0..due {
        disk(input.write_all(frame.as_raw()))?;
        *next += PERIOD;
    }
    Ok(())
}

type Reply = tokio::sync::oneshot::Sender<Result<()>>;
enum Control {
    Pause(bool, Reply),
    Switch(Source, Reply),
    Stop,
}

pub struct Screen {
    control: mpsc::SyncSender<Control>,
    completed: tokio::sync::oneshot::Receiver<Result<()>>,
}

pub fn discard_video(db: &Database, session: &str) -> Result<()> {
    crate::db::validation::id(session)?;
    super::remove_part(db.recordings_dir(), &screen_name(session))
}

fn encoder(file: File) -> Result<Process> {
    Ok(Process(
        ffmpeg()?
            .args([
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgba",
                "-video_size",
                "1280x720",
                "-framerate",
                "30",
                "-i",
                "pipe:0",
                "-an",
                "-c:v",
                "libvpx",
                "-deadline",
                "realtime",
                "-cpu-used",
                "8",
                "-b:v",
                "2000k",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "60",
                "-cluster_time_limit",
                "1000",
                "-flush_packets",
                "1",
                "-f",
                "webm",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::from(file))
            .spawn()
            .map_err(|_| ErrorKey::CaptureUnavailable)?,
    ))
}

impl Screen {
    pub async fn start(
        db: Database,
        session: String,
        source: Source,
        latest: Arc<Mutex<Option<Frame>>>,
        failed: Arc<AtomicBool>,
    ) -> Result<Self> {
        crate::db::validation::id(&session)?;
        let (send, control) = mpsc::sync_channel(8);
        let (ready, started) = tokio::sync::oneshot::channel();
        let (done, completed) = tokio::sync::oneshot::channel();
        thread::Builder::new()
            .name("loopin-screen".into())
            .spawn(move || {
                let setup = (|| -> Result<_> {
                    let root = disk(media::checked_root(db.recordings_dir()))?;
                    let capture = Capture::open(&source)?;
                    let initial = capture.frame(true)?.ok_or(ErrorKey::CaptureUnavailable)?;
                    let file = disk(
                        OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(root.join(screen_name(&session))),
                    )?;
                    let sync = disk(file.try_clone())?;
                    let process = encoder(file)?;
                    Ok((capture, fit(&initial), sync, process))
                })();
                let (mut capture, mut frame, sync, mut process) = match setup {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let Some(mut input) = process.0.stdin.take() else {
                    let _ = ready.send(Err(ErrorKey::Internal.into()));
                    return;
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                let mut paused = true;
                let mut next = Instant::now();
                let mut checkpoint = Instant::now();
                let mut preview_at = Instant::now();
                let mut result = Ok(());
                loop {
                    let timeout = if paused {
                        Duration::from_millis(100)
                    } else {
                        next.saturating_duration_since(Instant::now())
                    };
                    match control.recv_timeout(timeout) {
                        Ok(Control::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Ok(Control::Pause(value, reply)) => {
                            paused = value;
                            next = Instant::now();
                            let _ = reply.send(Ok(()));
                            continue;
                        }
                        Ok(Control::Switch(source, reply)) => {
                            let changed = Capture::open(&source).and_then(|new| {
                                let first = new.frame(true)?.ok_or(ErrorKey::CaptureUnavailable)?;
                                Ok((new, fit(&first)))
                            });
                            // Preserve the audio timeline during acquisition of
                            // the new source by repeating the previous frame.
                            if !paused {
                                if let Err(error) = write_due(&mut input, &frame, &mut next) {
                                    let _ = reply.send(Err(error.clone()));
                                    result = Err(error);
                                    break;
                                }
                            }
                            let _ = reply.send(changed.map(|(new, first)| {
                                capture = new;
                                frame = first;
                            }));
                            continue;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) if paused => continue,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    match capture.frame(false) {
                        Ok(Some(updated)) => frame = fit(&updated),
                        Ok(None) => {}
                        Err(error) => {
                            result = Err(error);
                            break;
                        }
                    }
                    // Reuse the latest frame when the OS has no new desktop update.
                    // Do not silently shorten a capture if the frame producer is late.
                    if let Err(error) = write_due(&mut input, &frame, &mut next) {
                        result = Err(error);
                        break;
                    }
                    if preview_at.elapsed() >= Duration::from_millis(200) {
                        let thumbnail =
                            imageops::resize(&frame, 640, 360, imageops::FilterType::Triangle);
                        if let Ok(mut preview) = latest.lock() {
                            *preview = Some(Frame {
                                width: 640,
                                height: 360,
                                pixels: thumbnail.into_raw(),
                            });
                        }
                        preview_at = Instant::now();
                    }
                    if checkpoint.elapsed() >= Duration::from_secs(3) {
                        if let Err(error) = disk(sync.sync_data()) {
                            result = Err(error);
                            break;
                        }
                        checkpoint = Instant::now();
                    }
                }
                drop(capture);
                drop(input);
                let saved = disk(process.0.wait()).and_then(|status| {
                    if status.success() {
                        disk(sync.sync_all())
                    } else {
                        Err(ErrorKey::CaptureInterrupted.into())
                    }
                });
                let result = result.and(saved);
                failed.store(result.is_err(), Ordering::Release);
                let _ = done.send(result);
            })
            .map_err(|_| ErrorKey::Internal)?;
        started.await.map_err(|_| ErrorKey::Internal)??;
        Ok(Self {
            control: send,
            completed,
        })
    }

    pub async fn pause(&self, paused: bool) -> Result<()> {
        let (send, reply) = tokio::sync::oneshot::channel();
        self.control
            .try_send(Control::Pause(paused, send))
            .map_err(|_| ErrorKey::CaptureInterrupted)?;
        reply.await.map_err(|_| ErrorKey::CaptureInterrupted)?
    }

    pub async fn switch(&self, source: Source) -> Result<()> {
        let (send, reply) = tokio::sync::oneshot::channel();
        self.control
            .try_send(Control::Switch(source, send))
            .map_err(|_| ErrorKey::CaptureInterrupted)?;
        reply.await.map_err(|_| ErrorKey::CaptureInterrupted)?
    }

    pub async fn stop(self) -> Result<()> {
        let _ = self.control.try_send(Control::Stop);
        self.completed
            .await
            .map_err(|_| ErrorKey::CaptureInterrupted)?
    }
}

// The original WAV journal stays intact until the WebM candidate has been
// durably written. If the process exits early, both inputs remain recoverable.
pub fn finish(db: &Database, session: &str) -> Result<SavedRecording> {
    let journal = db.run_blocking(|conn, _| Journal::read(conn, session))?;
    let root = disk(media::checked_root(db.recordings_dir()))?;
    let video = disk(media::checked_path(&root, &screen_name(session)))?;
    if journal.kind == RecordingMode::Screen && journal.publishing {
        let saved = super::seal(db, &journal)?;
        let _ = fs::remove_file(video);
        return Ok(saved);
    }
    if journal.kind != RecordingMode::Wasapi {
        return Err(ErrorKey::EmptyRecording.into());
    }
    let video_file = disk(File::open(&video))?;
    let video_size = disk(video_file.metadata())?.len();
    let video_duration = containers::webm_video_duration(video_file, video_size)?;
    let length = format!("{:.3}", video_duration as f64 / 1000.0);
    let padding = format!("apad=whole_dur={length}");
    let candidate = root.join(journal.candidate());
    super::remove_part(&root, &journal.candidate())?;
    let mut mux = ffmpeg()?;
    mux.args([
        "-protocol_whitelist",
        "file,pipe",
        "-fflags",
        "+discardcorrupt",
        "-i",
    ])
    .arg(&video);
    if journal.bytes > 44 {
        let audio = disk(media::checked_path(&root, &journal.part()))?;
        containers::repair_wav(&audio, journal.bytes)?;
        mux.args(["-protocol_whitelist", "file,pipe", "-i"])
            .arg(audio);
    } else {
        // Video can be durable before the first native audio checkpoint.
        mux.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono"]);
    }
    let mut process = Process(
        mux.args([
            "-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-c:a", "libopus", "-af", &padding,
            "-t", &length, "-f", "webm", "-n",
        ])
        .arg(&candidate)
        .stdout(Stdio::null())
        .spawn()
        .map_err(|_| ErrorKey::CaptureUnavailable)?,
    );
    if !disk(process.0.wait())?.success() {
        return Err(ErrorKey::CaptureInterrupted.into());
    }
    let output = disk(OpenOptions::new().read(true).write(true).open(&candidate))?;
    disk(output.sync_all())?;
    let size = disk(output.metadata())?.len();
    let duration = containers::webm_video_duration(output, size)?;
    db.run_blocking(|conn, _| {
        if conn.execute("UPDATE media_staging SET kind='screen', mime='video/webm', phase='publishing', bytes_committed=?2, duration_ms=?3 WHERE session_id=?1 AND kind='wasapi' AND phase='writing'",
            rusqlite::params![session, size as i64, duration as i64])? != 1 {
            return Err(ErrorKey::Conflict.into());
        }
        Ok(())
    })?;
    let journal = db.run_blocking(|conn, _| Journal::read(conn, session))?;
    let saved = super::seal(db, &journal)?;
    let _ = fs::remove_file(video);
    Ok(saved)
}

pub fn recover(db: &Database) -> Result<Vec<RecoveryEntry>> {
    let sessions = db.run_blocking(|conn, _| {
        let mut stmt = conn.prepare(
            "SELECT session_id, meeting_id FROM media_staging WHERE kind IN ('wasapi','screen')",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })?;
    let mut entries = Vec::new();
    let mut skip = Vec::new();
    for (session, meeting) in sessions {
        let path = db.recordings_dir().join(screen_name(&session));
        if !path.is_file() {
            continue;
        }
        if disk(path.metadata())?.len() == 0 {
            let _ = super::remove_part(db.recordings_dir(), &screen_name(&session));
            continue;
        }
        skip.push(session.clone());
        entries.push(match finish(db, &session) {
            Ok(saved) => RecoveryEntry::Recovered {
                session_id: session,
                saved,
            },
            Err(error) => RecoveryEntry::Failed {
                session_id: session,
                meeting_id: meeting,
                error,
            },
        });
    }
    entries.extend(super::recover(db, &skip)?);
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letterbox_preserves_aspect_ratio() {
        let source = RgbaImage::from_pixel(100, 100, image::Rgba([255, 0, 0, 255]));
        let output = fit(&source);
        assert_eq!(output.dimensions(), (1280, 720));
        assert_eq!(output.get_pixel(0, 360).0, [0, 0, 0, 255]);
        assert_eq!(output.get_pixel(640, 360).0, [255, 0, 0, 255]);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires a visible synthetic Windows fixture window and FFmpeg"]
    async fn captures_fixture_window() {
        let title = std::env::var("LOOPIN_CAPTURE_WINDOW_TEST").unwrap();
        let source = sources()
            .unwrap()
            .into_iter()
            .find(|source| source.kind == SourceKind::Window && source.title == title)
            .expect("fixture window not found");
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().to_path_buf()).unwrap();
        let meeting_id = uuid::Uuid::new_v4().to_string();
        let session_id = uuid::Uuid::new_v4().to_string();
        db.run_blocking(|conn, root| {
            Database::create_meeting(
                conn,
                root,
                CreateMeetingInput {
                    id: meeting_id.clone(),
                    title: "WGC fixture".into(),
                    spoken_language: SpokenLanguage::EnUs,
                },
            )
        })
        .unwrap();
        let preview = Arc::new(Mutex::new(None));
        let screen = Screen::start(
            db.clone(),
            session_id.clone(),
            source,
            preview.clone(),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
        let audio = super::super::wasapi::start_screen_audio(
            Arc::new(|_| {}),
            db.clone(),
            StartWasapiInput {
                meeting_id,
                session_id: session_id.clone(),
                mic: false,
                loopback: false,
            },
        )
        .await
        .unwrap();
        screen.pause(false).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1300)).await;
        screen.pause(true).await.unwrap();
        audio.pause(true).await.unwrap();
        let thumbnail = preview.lock().unwrap().take().expect("no capture preview");
        let pixel = ((thumbnail.height / 2 * thumbnail.width + thumbnail.width / 2) * 4) as usize;
        assert!(thumbnail.pixels[pixel + 2] > 150, "fixture color absent");
        tokio::time::sleep(Duration::from_millis(300)).await;
        audio.pause(false).await.unwrap();
        screen.pause(false).await.unwrap();
        tokio::time::sleep(Duration::from_millis(700)).await;
        audio.stop().await;
        screen.stop().await.unwrap();
        let saved = finish(&db, &session_id).unwrap();
        assert_eq!(saved.recording.media.mime, MediaMime::VideoWebm);
        assert!(saved.recording.duration_ms >= 1000);
    }

    #[test]
    #[ignore = "requires an FFmpeg executable with VP8 and Opus"]
    fn recovers_screen_and_audio_as_one_recording() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().to_path_buf()).unwrap();
        let meeting = uuid::Uuid::new_v4().to_string();
        let session = uuid::Uuid::new_v4().to_string();
        db.run_blocking(|conn, root| {
            Database::create_meeting(
                conn,
                root,
                CreateMeetingInput {
                    id: meeting.clone(),
                    title: "Synthetic screen".into(),
                    spoken_language: SpokenLanguage::EnUs,
                },
            )
        })
        .unwrap();
        let journal = Journal::new(
            session.clone(),
            meeting.clone(),
            RecordingMode::Wasapi,
            MediaMime::AudioWav,
        );
        let (file, _) = super::super::reserve(&db, &journal).unwrap();
        let mut wav = hound::WavWriter::new(
            file,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..48_000 {
            wav.write_sample(100_i16).unwrap();
        }
        wav.finalize().unwrap();
        db.run_blocking(|conn, _| super::super::checkpoint(conn, &session, 96_044, 1000))
            .unwrap();
        let path = db.recordings_dir().join(screen_name(&session));
        let mut process = encoder(File::create(&path).unwrap()).unwrap();
        let mut input = process.0.stdin.take().unwrap();
        let pixels = RgbaImage::from_pixel(WIDTH, HEIGHT, image::Rgba([90, 180, 30, 255]));
        for _ in 0..30 {
            input.write_all(pixels.as_raw()).unwrap();
        }
        drop(input);
        assert!(process.0.wait().unwrap().success());
        let legacy = super::super::recover(&db, &[]).unwrap();
        assert!(matches!(&legacy[..], [RecoveryEntry::Failed { .. }]));
        assert!(path.exists());
        let recovered = recover(&db).unwrap();
        assert!(
            matches!(&recovered[..], [RecoveryEntry::Recovered { saved, .. }]
            if saved.recording.media.mime == MediaMime::VideoWebm)
        );
        assert!(!path.exists());
        let meeting = db
            .run_blocking(|conn, root| {
                Database::get_meeting(
                    conn,
                    root,
                    MeetingRef {
                        meeting_id: meeting,
                    },
                )
            })
            .unwrap();
        assert_eq!(meeting.recordings.len(), 1);
        assert!(meeting.recordings[0].duration_ms >= 900);
    }
}
