use super::{Frames, Source, SourceKind, PERIOD};
use crate::model::{ErrorKey, Result};
use image::RgbaImage;
use std::{sync::Arc, time::Instant};
use windows_capture::{
    capture::{CaptureControl, Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    monitor::Monitor,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
    window::Window,
};

pub fn sources() -> Result<Vec<Source>> {
    let mut items = Vec::new();
    for monitor in Monitor::enumerate().map_err(|_| ErrorKey::CaptureUnavailable)? {
        if let Ok(title) = monitor.name() {
            items.push(Source {
                id: monitor.as_raw_hmonitor() as usize as u64,
                title,
                kind: SourceKind::Display,
            });
        }
    }
    if let Ok(windows) = Window::enumerate() {
        for window in windows {
            if let Ok(title) = window.title() {
                if !title.trim().is_empty() {
                    items.push(Source {
                        id: window.as_raw_hwnd() as usize as u64,
                        title,
                        kind: SourceKind::Window,
                    });
                }
            }
        }
    }
    if items.is_empty() {
        return Err(ErrorKey::CaptureUnavailable.into());
    }
    Ok(items)
}

struct Handler {
    frames: Arc<Frames>,
    scratch: Vec<u8>,
    last: Option<Instant>,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Arc<Frames>;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(context: Context<Self::Flags>) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            frames: context.flags,
            scratch: Vec::new(),
            last: None,
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _: InternalCaptureControl,
    ) -> std::result::Result<(), Self::Error> {
        if self.last.is_some_and(|last| last.elapsed() < PERIOD) {
            return Ok(());
        }
        self.last = Some(Instant::now());
        let (width, height) = (frame.width(), frame.height());
        let buffer = frame.buffer()?;
        let pixels = buffer.as_nopadding_buffer(&mut self.scratch).to_vec();
        if let Some(frame) = RgbaImage::from_raw(width, height, pixels) {
            self.frames.put(frame);
        }
        Ok(())
    }

    fn on_closed(&mut self) -> std::result::Result<(), Self::Error> {
        self.frames.end();
        Ok(())
    }
}

type Control = CaptureControl<Handler, <Handler as GraphicsCaptureApiHandler>::Error>;

pub(super) struct Capture {
    control: Option<Control>,
    frames: Arc<Frames>,
}

impl Capture {
    fn start<T>(item: T) -> Result<Self>
    where
        T: TryInto<GraphicsCaptureItemType> + Send + 'static,
    {
        let frames = Arc::new(Frames::default());
        let settings = Settings::new(
            item,
            CursorCaptureSettings::Default,
            DrawBorderSettings::Default,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Rgba8,
            frames.clone(),
        );
        let control =
            Handler::start_free_threaded(settings).map_err(|_| ErrorKey::CaptureUnavailable)?;
        Ok(Self {
            control: Some(control),
            frames,
        })
    }

    pub(super) fn open(source: &Source) -> Result<Self> {
        match source.kind {
            SourceKind::Display => {
                let monitor = Monitor::enumerate()
                    .map_err(|_| ErrorKey::CaptureUnavailable)?
                    .into_iter()
                    .find(|item| item.as_raw_hmonitor() as usize as u64 == source.id)
                    .ok_or(ErrorKey::NotFound)?;
                Self::start(monitor)
            }
            SourceKind::Window => {
                let window = Window::enumerate()
                    .map_err(|_| ErrorKey::CaptureUnavailable)?
                    .into_iter()
                    .find(|item| {
                        item.as_raw_hwnd() as usize as u64 == source.id
                            && item.title().ok().as_deref() == Some(&source.title)
                    })
                    .ok_or(ErrorKey::NotFound)?;
                Self::start(window)
            }
        }
    }

    pub(super) fn frame(&self, first: bool) -> Result<Option<RgbaImage>> {
        if self
            .control
            .as_ref()
            .is_none_or(|control| control.is_finished())
        {
            return Err(ErrorKey::CaptureInterrupted.into());
        }
        self.frames.take(first)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(control) = self.control.take() {
            let _ = control.stop();
        }
    }
}
