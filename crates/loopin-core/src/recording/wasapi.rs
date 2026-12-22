use super::*;
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SampleFormat, SizedSample,
};
use hound::{SampleFormat as WavFormat, WavSpec, WavWriter};
use rtrb::{Consumer, RingBuffer};
use rubato::{
    Resampler, SincFixedOut, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use std::sync::Arc;
use std::{
    io::BufWriter,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

pub type EventSink = Arc<dyn Fn(RecordingEvent) + Send + Sync>;
#[derive(Debug, Clone)]
pub enum RecordingEvent {
    Error(RecordingErrorEvent),
    Level(WasapiLevelEvent),
}

const RATE: u32 = 48_000;
const FRAMES: usize = 480;
const BLOCK: Duration = Duration::from_millis(10);
const BUFFER_TARGET: f64 = 50.0;

enum Control {
    Status(oneshot::Sender<WasapiStarted>),
    Pause(bool, oneshot::Sender<Result<WasapiStarted>>),
    Gain([f32; 2]),
    Stop,
}

pub struct Native {
    pub input: StartWasapiInput,
    pub start: WasapiStarted,
    control: mpsc::Sender<Control>,
    done: oneshot::Receiver<()>,
}

impl Native {
    pub async fn status(&self) -> Result<WasapiStarted> {
        let (send, receive) = oneshot::channel();
        self.control
            .send(Control::Status(send))
            .map_err(|_| ErrorKey::CaptureInterrupted)?;
        receive
            .await
            .map_err(|_| ErrorKey::CaptureInterrupted.into())
    }

    pub async fn pause(&self, pause: bool) -> Result<WasapiStarted> {
        let (send, receive) = oneshot::channel();
        self.control
            .send(Control::Pause(pause, send))
            .map_err(|_| ErrorKey::CaptureInterrupted)?;
        receive.await.map_err(|_| ErrorKey::CaptureInterrupted)?
    }

    pub fn gain(&self, mic: f32, system: f32) -> Result<()> {
        self.control
            .send(Control::Gain([mic, system]))
            .map_err(|_| ErrorKey::CaptureInterrupted.into())
    }

    pub async fn stop(self) {
        let _ = self.control.send(Control::Stop);
        let _ = self.done.await;
    }
}

struct Source {
    stream: cpal::Stream,
    ring: Consumer<f32>,
    error: Arc<AtomicBool>,
    overrun: Arc<AtomicBool>,
    source_rate: u32,
    resampler: SincFixedOut<f32>,
    input: Vec<Vec<f32>>,
    output: Vec<Vec<f32>>,
}

struct StreamStatus {
    error: Arc<AtomicBool>,
    overrun: Arc<AtomicBool>,
    admission: Arc<AtomicBool>,
}

fn stream<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut producer: rtrb::Producer<f32>,
    status: &StreamStatus,
) -> std::result::Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let StreamStatus {
        error,
        overrun,
        admission,
    } = status;
    let (error, overrun, admission) = (error.clone(), overrun.clone(), admission.clone());
    device.build_input_stream::<T, _, _>(
        config,
        move |data, _| {
            if !admission.load(Ordering::Acquire) {
                return;
            }
            for frame in data.chunks_exact(channels) {
                let mono = frame
                    .iter()
                    .copied()
                    .map(|value| {
                        let value = f32::from_sample_(value);
                        if value.is_finite() {
                            value.clamp(-1.0, 1.0)
                        } else {
                            0.0
                        }
                    })
                    .sum::<f32>()
                    / channels as f32;
                if producer.push(mono).is_err() {
                    overrun.store(true, Ordering::Release);
                    break;
                }
            }
        },
        move |stream_error| {
            // WASAPI continues delivering samples after a buffer discontinuity.
            if stream_error.kind() != cpal::ErrorKind::Xrun {
                error.store(true, Ordering::Release);
            }
        },
        None,
    )
}

impl Source {
    fn open(host: &cpal::Host, loopback: bool, admission: &Arc<AtomicBool>) -> Option<Self> {
        let (device, config) = if loopback {
            let device = host.default_output_device()?;
            let config = device.default_output_config().ok()?;
            (device, config)
        } else {
            let device = host.default_input_device()?;
            let config = device.default_input_config().ok()?;
            (device, config)
        };
        let source_rate = config.sample_rate();
        if source_rate == 0 || config.channels() == 0 {
            return None;
        }
        let (producer, ring) = RingBuffer::new((source_rate / 2) as usize);
        let status = StreamStatus {
            error: Arc::new(AtomicBool::new(false)),
            overrun: Arc::new(AtomicBool::new(false)),
            admission: admission.clone(),
        };
        // CPAL's WASAPI / CoreAudio (macOS 14.2+ process tap) input builder enables loopback on a render device.
        let settings = config.config();
        let stream = match config.sample_format() {
            SampleFormat::I8 => stream::<i8>(&device, settings, producer, &status),
            SampleFormat::I16 => stream::<i16>(&device, settings, producer, &status),
            SampleFormat::I24 => stream::<cpal::I24>(&device, settings, producer, &status),
            SampleFormat::I32 => stream::<i32>(&device, settings, producer, &status),
            SampleFormat::I64 => stream::<i64>(&device, settings, producer, &status),
            SampleFormat::U8 => stream::<u8>(&device, settings, producer, &status),
            SampleFormat::U16 => stream::<u16>(&device, settings, producer, &status),
            SampleFormat::U24 => stream::<cpal::U24>(&device, settings, producer, &status),
            SampleFormat::U32 => stream::<u32>(&device, settings, producer, &status),
            SampleFormat::U64 => stream::<u64>(&device, settings, producer, &status),
            SampleFormat::F32 => stream::<f32>(&device, settings, producer, &status),
            SampleFormat::F64 => stream::<f64>(&device, settings, producer, &status),
            _ => return None,
        }
        .ok()?;
        let resampler = SincFixedOut::new(
            f64::from(RATE) / f64::from(source_rate),
            1.01,
            SincInterpolationParameters {
                sinc_len: 128,
                f_cutoff: 0.95,
                interpolation: SincInterpolationType::Linear,
                oversampling_factor: 128,
                window: WindowFunction::BlackmanHarris2,
            },
            FRAMES,
            1,
        )
        .ok()?;
        let input = resampler.input_buffer_allocate(true);
        let output = resampler.output_buffer_allocate(true);
        stream.play().ok()?;
        Some(Self {
            stream,
            ring,
            error: status.error,
            overrun: status.overrun,
            source_rate,
            resampler,
            input,
            output,
        })
    }

    fn reset(&mut self) {
        for _ in 0..self.ring.slots() {
            let _ = self.ring.pop();
        }
        self.resampler.reset();
        self.overrun.store(false, Ordering::Release);
    }

    fn mix_block(&mut self, adjust: bool) -> &[f32] {
        if self.overrun.swap(false, Ordering::AcqRel) {
            self.reset();
        }
        if adjust {
            let queued = self.ring.slots() as f64 * 1000.0 / f64::from(self.source_rate);
            let ratio = (1.0 - 0.005 * (queued - BUFFER_TARGET) / BUFFER_TARGET).clamp(0.99, 1.01);
            let _ = self.resampler.set_resample_ratio_relative(ratio, true);
        }
        let frames = self.resampler.input_frames_next();
        for sample in &mut self.input[0][..frames] {
            *sample = self.ring.pop().unwrap_or(0.0);
        }
        if self
            .resampler
            .process_into_buffer(&self.input, &mut self.output, None)
            .is_err()
        {
            self.output[0].fill(0.0);
        }
        &self.output[0][..FRAMES]
    }
}

struct Mixer {
    events: EventSink,
    db: Database,
    host: cpal::Host,
    journal: Journal,
    current: WasapiStarted,
    admission: Arc<AtomicBool>,
    sources: [Option<Source>; 2],
    sync_file: File,
    writer: WavWriter<BufWriter<File>>,
    blocks: u64,
    sums: [f32; 3],
    meter_blocks: usize,
    last_reopen: [Option<Instant>; 2],
    requested: [bool; 2],
    gain: [f32; 2],
    allow_silence: bool,
}

impl Mixer {
    fn checkpoint(&mut self) -> Result<()> {
        self.writer.flush().map_err(|_| ErrorKey::DiskIo)?;
        disk(self.sync_file.sync_data())?;
        self.db.run_blocking(|db, _| {
            checkpoint(
                db,
                &self.journal.session,
                44 + self.blocks * FRAMES as u64 * 2,
                self.current.session.active_ms,
            )
        })
    }

    fn event(&self, error: IpcError, recoverable: bool) {
        (self.events)(RecordingEvent::Error(RecordingErrorEvent {
            session_id: self.journal.session.clone(),
            error,
            recoverable,
        }));
    }

    fn set_paused(&mut self, pause: bool) -> Result<()> {
        let state = if pause {
            SessionState::Paused
        } else {
            SessionState::Recording
        };
        if self.current.session.state == state {
            return Ok(());
        }
        self.admission.store(false, Ordering::Release);
        for source in self.sources.iter_mut().flatten() {
            let result = if pause {
                source.stream.pause()
            } else {
                source.stream.play()
            };
            if result.is_err() {
                source.error.store(true, Ordering::Release);
            }
            source.reset();
        }
        self.sums = [0.; 3];
        self.meter_blocks = 0;
        self.current.session.state = state;
        if pause {
            self.checkpoint()?;
        } else {
            self.admission.store(true, Ordering::Release);
        }
        Ok(())
    }

    fn block(&mut self) -> Result<()> {
        for (index, source) in self.sources.iter_mut().enumerate() {
            if source
                .as_ref()
                .is_some_and(|source| source.error.load(Ordering::Acquire))
            {
                source.take();
            }
            if source.is_none()
                && self.requested[index]
                && self.last_reopen[index]
                    .is_none_or(|last| last.elapsed() > Duration::from_secs(5))
            {
                self.last_reopen[index] = Some(Instant::now());
                *source = Source::open(&self.host, index == 1, &self.admission);
            }
        }
        let available = self.sources.iter().flatten().count();
        if available == 0 && !self.allow_silence {
            return Err(ErrorKey::CaptureInterrupted.into());
        }
        let (mic, loopback) = (self.sources[0].is_some(), self.sources[1].is_some());
        if self.current.mic != mic || self.current.loopback != loopback {
            self.current.mic = mic;
            self.current.loopback = loopback;
            self.sums = [0.; 3];
            self.meter_blocks = 0;
            if self.requested != [mic, loopback] {
                self.event(ErrorKey::CaptureDegraded.into(), true);
            }
        }
        let adjust = self.blocks.is_multiple_of(100);
        let [mic, system] = &mut self.sources;
        let silence = [0.; FRAMES];
        let mic = mic
            .as_mut()
            .map_or(silence.as_slice(), |s| s.mix_block(adjust));
        let system = system
            .as_mut()
            .map_or(silence.as_slice(), |s| s.mix_block(adjust));
        let mut samples = self.writer.get_i16_writer(FRAMES as u32);
        for i in 0..FRAMES {
            let mic = mic[i].clamp(-1., 1.) * self.gain[0];
            let system = system[i].clamp(-1., 1.) * self.gain[1];
            let mix = ((mic + system) / available as f32).clamp(-1., 1.);
            self.sums[0] += mic * mic;
            self.sums[1] += system * system;
            self.sums[2] += mix * mix;
            samples.write_sample((mix * if mix < 0. { 32768. } else { 32767. }).round() as i16);
        }
        samples.flush().map_err(|_| ErrorKey::DiskIo)?;
        self.blocks += 1;
        self.current.session.active_ms = self.blocks * 10;
        self.meter_blocks += 1;
        if self.meter_blocks == 7 {
            let rms = |index: usize| {
                (self.sums[index] / (self.meter_blocks * FRAMES) as f32)
                    .sqrt()
                    .clamp(0., 1.)
            };
            let level_event = WasapiLevelEvent {
                session_id: self.journal.session.clone(),
                active_ms: self.current.session.active_ms,
                mic_rms: self.current.mic.then(|| rms(0)),
                loopback_rms: self.current.loopback.then(|| rms(1)),
                mix_rms: rms(2),
            };
            (self.events)(RecordingEvent::Level(level_event));
            self.sums = [0.; 3];
            self.meter_blocks = 0;
        }
        if self.blocks.is_multiple_of(500) {
            self.checkpoint()?;
        }
        Ok(())
    }

    fn run(mut self, control: mpsc::Receiver<Control>) {
        let mut deadline = Instant::now() + Duration::from_millis(BUFFER_TARGET as u64);
        let result = loop {
            let paused = self.current.session.state == SessionState::Paused;
            let message = if paused {
                control
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            } else {
                control.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            };
            match message {
                Ok(Control::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
                Ok(Control::Status(reply)) => {
                    let _ = reply.send(self.current.clone());
                }
                Ok(Control::Gain(gains)) => {
                    self.gain = gains;
                }
                Ok(Control::Pause(pause, reply)) => {
                    let result = self.set_paused(pause);
                    let _ = reply.send(result.clone().map(|()| self.current.clone()));
                    if result.is_err() {
                        break result;
                    }
                    if !pause && paused {
                        deadline = Instant::now() + Duration::from_millis(BUFFER_TARGET as u64);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if deadline.elapsed() > Duration::from_secs(1) {
                        break Err(ErrorKey::CaptureInterrupted.into());
                    }
                    if (self.blocks + 1) * FRAMES as u64 * 2 + 36 > u64::from(u32::MAX) {
                        break Err(IpcError::limit(u64::from(u32::MAX) - 37));
                    }
                    if let Err(error) = self.block() {
                        break Err(error);
                    }
                    deadline += BLOCK;
                }
            }
        };
        self.admission.store(false, Ordering::Release);
        self.sources = [None, None];
        let checkpoint_result = self.checkpoint();
        if let Err(error) = result.and(checkpoint_result) {
            self.event(error, self.blocks > 0);
        }
        let _ = self.writer.finalize();
    }
}

pub async fn start(events: EventSink, db: Database, input: StartWasapiInput) -> Result<Native> {
    start_mixer(events, db, input, false).await
}

#[cfg(feature = "native-screen")]
pub async fn start_screen_audio(
    events: EventSink,
    db: Database,
    input: StartWasapiInput,
) -> Result<Native> {
    start_mixer(events, db, input, true).await
}

async fn start_mixer(
    events: EventSink,
    db: Database,
    input: StartWasapiInput,
    allow_silence: bool,
) -> Result<Native> {
    let (control, receiver) = mpsc::channel();
    let (started, ready) = oneshot::channel();
    let (done, completed) = oneshot::channel();
    let request = input.clone();
    thread::Builder::new()
        .name("loopin-wasapi".into())
        .spawn(move || {
            let build = || -> Result<Mixer> {
                #[cfg(windows)]
                let host = cpal::host_from_id(cpal::HostId::Wasapi)
                    .map_err(|_| ErrorKey::CaptureUnavailable)?;
                #[cfg(target_os = "macos")]
                let host = cpal::host_from_id(cpal::HostId::CoreAudio)
                    .map_err(|_| ErrorKey::CaptureUnavailable)?;
                let admission = Arc::new(AtomicBool::new(false));
                let mic = request
                    .mic
                    .then(|| Source::open(&host, false, &admission))
                    .flatten();
                let loopback = request
                    .loopback
                    .then(|| Source::open(&host, true, &admission))
                    .flatten();
                if mic.is_none() && loopback.is_none() && !allow_silence {
                    return Err(ErrorKey::CaptureUnavailable.into());
                }
                let journal = Journal::new(
                    request.session_id.clone(),
                    request.meeting_id.clone(),
                    RecordingMode::Wasapi,
                    MediaMime::AudioWav,
                );
                let (file, _) = reserve(&db, &journal)?;
                let current = WasapiStarted {
                    session: RecordingSession {
                        session_id: journal.session.clone(),
                        meeting_id: journal.meeting.clone(),
                        active_ms: 0,
                        state: SessionState::Recording,
                    },
                    mic: mic.is_some(),
                    loopback: loopback.is_some(),
                };
                let writer = (|| {
                    let sync_file = disk(file.try_clone())?;
                    let writer = WavWriter::new(
                        BufWriter::new(file),
                        WavSpec {
                            channels: 1,
                            sample_rate: RATE,
                            bits_per_sample: 16,
                            sample_format: WavFormat::Int,
                        },
                    )
                    .map_err(|_| ErrorKey::DiskIo)?;
                    Ok((sync_file, writer))
                })();
                let (sync_file, writer) = match writer {
                    Ok(pair) => pair,
                    Err(error) => {
                        let _ = discard(&db, &journal);
                        return Err(error);
                    }
                };
                let last_reopen = [
                    (!current.mic).then(Instant::now),
                    (!current.loopback).then(Instant::now),
                ];
                Ok(Mixer {
                    events,
                    db,
                    host,
                    journal,
                    current,
                    admission,
                    sources: [mic, loopback],
                    sync_file,
                    writer,
                    blocks: 0,
                    sums: [0.; 3],
                    meter_blocks: 0,
                    last_reopen,
                    requested: [request.mic, request.loopback],
                    gain: [1.; 2],
                    allow_silence,
                })
            };
            match build() {
                Ok(mut mixer) => {
                    if let Err(error) = mixer.checkpoint() {
                        let db = mixer.db.clone();
                        let journal = mixer.journal;
                        drop(mixer.writer);
                        drop(mixer.sync_file);
                        let _ = discard(&db, &journal);
                        let _ = started.send(Err(error));
                    } else if started.send(Ok(mixer.current.clone())).is_ok() {
                        if request.mic != mixer.current.mic
                            || request.loopback != mixer.current.loopback
                        {
                            mixer.event(ErrorKey::CaptureDegraded.into(), true);
                        }
                        mixer.admission.store(true, Ordering::Release);
                        mixer.run(receiver);
                    }
                }
                Err(error) => {
                    let _ = started.send(Err(error));
                }
            }
            let _ = done.send(());
        })
        .map_err(|_| ErrorKey::Internal)?;
    let start = ready.await.map_err(|_| ErrorKey::Internal)??;
    Ok(Native {
        input,
        start,
        control,
        done: completed,
    })
}
