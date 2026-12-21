use crate::{
    db::Database,
    model::{ErrorKey, Result},
};
use rodio::{Decoder, DeviceSinkBuilder, Player};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
        Arc,
    },
    thread,
    time::Duration,
};

#[derive(Debug)]
pub enum Command {
    Toggle,
    Seek(u64),
    Speed(f32),
}

#[derive(Debug, Default)]
struct Status {
    position: AtomicU64,
    playing: AtomicBool,
    finished: AtomicBool,
    failed: AtomicBool,
}

#[derive(Debug)]
pub struct Playback {
    commands: SyncSender<Command>,
    status: Arc<Status>,
}

impl Playback {
    pub async fn start(db: Database, path: PathBuf, position: u64) -> Result<Arc<Self>> {
        let (commands, receiver) = mpsc::sync_channel(32);
        let (ready, started) = tokio::sync::oneshot::channel();
        let status = Arc::new(Status::default());
        let worker_status = status.clone();
        thread::Builder::new()
            .name("loopin-playback".into())
            .spawn(move || {
                let initialize = || -> Result<_> {
                    let path = checked_path(&db, &path)?;
                    let file = File::open(path).map_err(|_| ErrorKey::DiskIo)?;
                    let source = Decoder::try_from(file).map_err(|_| ErrorKey::UnsupportedMedia)?;
                    let sink = DeviceSinkBuilder::open_default_sink()
                        .map_err(|_| ErrorKey::CaptureUnavailable)?;
                    let player = Player::connect_new(&sink.mixer());
                    player.append(source);
                    if position > 0 {
                        player
                            .try_seek(Duration::from_millis(position))
                            .map_err(|_| ErrorKey::UnsupportedMedia)?;
                    }
                    Ok((sink, player))
                };
                let (_sink, player) = match initialize() {
                    Ok(pair) => pair,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                let mut speed = 1.0_f32;
                loop {
                    match receiver.recv_timeout(Duration::from_millis(60)) {
                        Ok(Command::Toggle) => {
                            if player.is_paused() {
                                player.play();
                            } else {
                                player.pause();
                            }
                        }
                        Ok(Command::Seek(ms)) => {
                            if player
                                .try_seek(Duration::from_secs_f64(
                                    ms as f64 / 1000.0 / speed as f64,
                                ))
                                .is_err()
                            {
                                worker_status.failed.store(true, Ordering::Release);
                            }
                        }
                        Ok(Command::Speed(value)) => {
                            if matches!(value, 1.0 | 1.25 | 1.5 | 2.0) {
                                let current = player.get_pos().as_secs_f64() * speed as f64;
                                speed = value;
                                player.set_speed(speed);
                                let _ = player
                                    .try_seek(Duration::from_secs_f64(current / speed as f64));
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    worker_status.position.store(
                        (player.get_pos().as_secs_f64() * 1000.0 * speed as f64) as u64,
                        Ordering::Release,
                    );
                    worker_status
                        .playing
                        .store(!player.is_paused() && !player.empty(), Ordering::Release);
                    worker_status
                        .finished
                        .store(player.empty(), Ordering::Release);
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
