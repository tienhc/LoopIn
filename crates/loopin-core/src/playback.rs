pub(crate) mod video;

use crate::{
    db::Database,
    model::{ErrorKey, MediaMime, Result},
};
use rodio::{Decoder, DeviceSinkBuilder, Player, Source};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
pub use video::Frame;

#[derive(Debug)]
pub enum Command {
    Toggle,
    Play,
    Seek(u64),
    Speed(f32),
}

#[derive(Debug, Default)]
struct Status {
    position: AtomicU64,
    playing: AtomicBool,
    finished: AtomicBool,
    failed: AtomicBool,
    frame: Mutex<Option<Frame>>,
    waveform: Mutex<Option<Vec<f32>>>,
}

#[derive(Debug)]
pub struct Playback {
    commands: SyncSender<Command>,
    status: Arc<Status>,
}

impl Playback {
    pub async fn start(
        db: Database,
        path: PathBuf,
        mime: MediaMime,
        position: u64,
        duration: u64,
        speed: f32,
    ) -> Result<Arc<Self>> {
        let (commands, receiver) = mpsc::sync_channel(32);
        let (ready, started) = tokio::sync::oneshot::channel();
        let status = Arc::new(Status::default());
        let worker_status = status.clone();
        thread::Builder::new()
            .name("loopin-playback".into())
            .spawn(move || {
                let is_video = matches!(
                    mime,
                    MediaMime::VideoWebm | MediaMime::VideoMp4 | MediaMime::VideoQuicktime
                );
                let initialize = || -> Result<_> {
                    let path = checked_path(&db, &path)?;
                    let mut temporary = None;
                    let mut audio_path = path.clone();
                    let mut source =
                        Decoder::try_from(File::open(&path).map_err(|_| ErrorKey::DiskIo)?).ok();
                    if source.is_none() && (is_video || mime == MediaMime::AudioWebm) {
                        let dir = tempfile::tempdir().map_err(|_| ErrorKey::DiskIo)?;
                        let pcm = dir.path().join("playback.wav");
                        if video::decode_audio(&path, &pcm, || ready.is_closed())? {
                            source = Some(
                                Decoder::try_from(File::open(&pcm).map_err(|_| ErrorKey::DiskIo)?)
                                    .map_err(|_| ErrorKey::UnsupportedMedia)?,
                            );
                            audio_path = pcm;
                        }
                        temporary = Some(Arc::new(dir));
                    }
                    let audio = if let Some(source) = source {
                        let sink = DeviceSinkBuilder::open_default_sink()
                            .map_err(|_| ErrorKey::CaptureUnavailable)?;
                        let player = Player::connect_new(&sink.mixer());
                        player.pause();
                        player.append(source);
                        player.set_speed(speed);
                        if position > 0 {
                            player
                                .try_seek(Duration::from_secs_f64(
                                    position as f64 / 1000.0 / speed as f64,
                                ))
                                .map_err(|_| ErrorKey::UnsupportedMedia)?;
                        }
                        Some((sink, player))
                    } else if is_video {
                        None
                    } else {
                        return Err(ErrorKey::UnsupportedMedia.into());
                    };
                    let video = if is_video {
                        Some(video::Video::open(&path, position)?)
                    } else {
                        None
                    };
                    Ok((path, audio_path, temporary, audio, video))
                };
                let (path, audio_path, temporary, audio, mut video) = match initialize() {
                    Ok(pair) => pair,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let player = audio.as_ref().map(|(_, player)| player);
                if ready.send(Ok(())).is_err() {
                    return;
                }
                if player.is_some() {
                    let status = Arc::downgrade(&worker_status);
                    let waveform_temp = temporary.clone();
                    let _ =
                        thread::Builder::new()
                            .name("loopin-waveform".into())
                            .spawn(move || {
                                let _temporary = waveform_temp;
                                if let Ok(peaks) =
                                    waveform(&audio_path, duration, || status.strong_count() == 0)
                                {
                                    if let Some(status) = status.upgrade() {
                                        if let Ok(mut waveform) = status.waveform.lock() {
                                            *waveform = Some(peaks);
                                        }
                                    }
                                }
                            });
                }
                let mut speed = speed;
                let mut position = position.min(duration);
                let mut clock = Instant::now();
                let mut paused = false;
                if let Some(player) = player {
                    player.play();
                }
                loop {
                    let command = receiver.recv_timeout(Duration::from_millis(25));
                    let now = Instant::now();
                    if !paused {
                        if let Some(player) = player.filter(|p| !p.empty()) {
                            position =
                                (player.get_pos().as_secs_f64() * 1000.0 * speed as f64) as u64;
                        } else if is_video {
                            position = position.saturating_add(
                                (now.duration_since(clock).as_secs_f64() * 1000.0 * speed as f64)
                                    as u64,
                            );
                        }
                    }
                    clock = now;
                    match command {
                        Ok(Command::Toggle) => {
                            paused = !paused;
                            if let Some(player) = player {
                                if paused {
                                    player.pause();
                                } else {
                                    player.play();
                                }
                            }
                        }
                        Ok(Command::Play) => {
                            paused = false;
                            if let Some(player) = player {
                                player.play();
                            }
                        }
                        Ok(Command::Seek(ms)) => {
                            position = ms.min(duration);
                            if let Some(player) = player {
                                if player
                                    .try_seek(Duration::from_secs_f64(
                                        position as f64 / 1000.0 / speed as f64,
                                    ))
                                    .is_err()
                                {
                                    worker_status.failed.store(true, Ordering::Release);
                                }
                            }
                            if is_video {
                                match video::Video::open(&path, position) {
                                    Ok(decoder) => video = Some(decoder),
                                    Err(_) => worker_status.failed.store(true, Ordering::Release),
                                }
                            }
                        }
                        Ok(Command::Speed(value)) => {
                            if matches!(value, 1.0 | 1.25 | 1.5 | 2.0) {
                                speed = value;
                                if let Some(player) = player {
                                    player.set_speed(speed);
                                    let _ = player.try_seek(Duration::from_secs_f64(
                                        position as f64 / 1000.0 / speed as f64,
                                    ));
                                }
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    if let Some(decoder) = video.as_mut() {
                        match decoder.frame_at(position) {
                            Ok(Some(frame)) => {
                                if let Ok(mut latest) = worker_status.frame.lock() {
                                    *latest = Some(frame);
                                }
                            }
                            Ok(None) => {}
                            Err(_) => {
                                worker_status.failed.store(true, Ordering::Release);
                                worker_status.finished.store(true, Ordering::Release);
                                break;
                            }
                        }
                    }
                    let finished = (duration > 0 && position >= duration)
                        || (!is_video && player.is_some_and(|p| p.empty()));
                    worker_status
                        .position
                        .store(position.min(duration), Ordering::Release);
                    worker_status
                        .playing
                        .store(!paused && !finished, Ordering::Release);
                    worker_status.finished.store(finished, Ordering::Release);
                    if finished {
                        break;
                    }
                }
            })
            .map_err(|_| ErrorKey::Internal)?;
        started.await.map_err(|_| ErrorKey::Internal)??;
        Ok(Arc::new(Self { commands, status }))
    }
    pub fn send(&self, command: Command) -> Result<()> {
        self.commands
            .try_send(command)
            .map_err(|_| ErrorKey::Busy.into())
    }
    pub fn position(&self) -> u64 {
        self.status.position.load(Ordering::Acquire)
    }
    pub fn playing(&self) -> bool {
        self.status.playing.load(Ordering::Acquire)
    }
    pub fn finished(&self) -> bool {
        self.status.finished.load(Ordering::Acquire)
    }
    pub fn take_error(&self) -> bool {
        self.status.failed.swap(false, Ordering::AcqRel)
    }
    pub fn take_frame(&self) -> Option<Frame> {
        self.status.frame.lock().ok()?.take()
    }
    pub fn take_waveform(&self) -> Option<Vec<f32>> {
        self.status.waveform.lock().ok()?.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_uses_real_audio_peaks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("peaks.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for index in 0..8_000 {
            writer
                .write_sample(if index < 4_000 { 0_i16 } else { 16_384_i16 })
                .unwrap();
        }
        writer.finalize().unwrap();
        let peaks = waveform(&path, 1000, || false).unwrap();
        assert_eq!(peaks.len(), WAVEFORM_BINS);
        assert!(peaks[..32].iter().all(|&peak| peak == 0.0));
        assert!(peaks[32..].iter().all(|&peak| (peak - 0.5).abs() < 0.01));
    }
}

const WAVEFORM_BINS: usize = 64;

fn waveform(path: &Path, duration: u64, cancelled: impl Fn() -> bool) -> Result<Vec<f32>> {
    let source = Decoder::try_from(File::open(path).map_err(|_| ErrorKey::DiskIo)?)
        .map_err(|_| ErrorKey::UnsupportedMedia)?;
    let samples = (source.sample_rate().get() as u64)
        .saturating_mul(u64::from(source.channels().get()))
        .saturating_mul(duration)
        / 1000;
    let mut peaks = vec![0.0_f32; WAVEFORM_BINS];
    for (index, sample) in source.enumerate() {
        if index.is_multiple_of(4096) && cancelled() {
            return Err(ErrorKey::Cancelled.into());
        }
        let bin = ((index as u64).saturating_mul(WAVEFORM_BINS as u64) / samples.max(1))
            .min(WAVEFORM_BINS as u64 - 1) as usize;
        if sample.is_finite() {
            peaks[bin] = peaks[bin].max(sample.abs().min(1.0));
        }
    }
    Ok(peaks)
}

fn checked_path(db: &Database, path: &Path) -> Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(ErrorKey::InvalidInput)?;
    let checked =
        crate::db::media::checked_path(db.recordings_dir(), name).map_err(|_| ErrorKey::DiskIo)?;
    if path.canonicalize().map_err(|_| ErrorKey::DiskIo)? != checked {
        return Err(ErrorKey::PermissionDenied.into());
    }
    Ok(checked)
}
