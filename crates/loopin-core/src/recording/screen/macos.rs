use super::{Frames, Source, SourceKind, HEIGHT, WIDTH};
use crate::model::{ErrorKey, Result};
use image::RgbaImage;
use screencapturekit::{cv::CVPixelBufferLockFlags, prelude::*};
use std::sync::Arc;

pub fn sources() -> Result<Vec<Source>> {
    let content = SCShareableContent::get().map_err(|_| ErrorKey::CaptureUnavailable)?;
    let mut items = Vec::new();
    for display in content.displays() {
        items.push(Source {
            id: display.display_id().into(),
            title: format!(
                "{} × {} · {}",
                display.width(),
                display.height(),
                display.display_id()
            ),
            kind: SourceKind::Display,
        });
    }
    for window in content.windows() {
        if window.is_on_screen() {
            if let Some(title) = window.title().filter(|title| !title.trim().is_empty()) {
                items.push(Source {
                    id: window.window_id().into(),
                    title,
                    kind: SourceKind::Window,
                });
            }
        }
    }
    if items.is_empty() {
        return Err(ErrorKey::CaptureUnavailable.into());
    }
    Ok(items)
}

struct Handler(Arc<Frames>);
impl SCStreamOutputTrait for Handler {
    fn did_output_sample_buffer(&self, sample: CMSampleBuffer, output: SCStreamOutputType) {
        if !matches!(output, SCStreamOutputType::Screen) {
            return;
        }
        let Some(buffer) = sample.pixel_buffer() else {
            return;
        };
        let Ok(guard) = buffer.lock(CVPixelBufferLockFlags::READ_ONLY) else {
            return;
        };
        let Some(bytes) = (unsafe { guard.as_slice() }) else {
            return;
        };
        let width = guard.width();
        let height = guard.height();
        let stride = guard.bytes_per_row();
        let Some(row_size) = width.checked_mul(4) else {
            return;
        };
        if stride < row_size || stride == 0 || height > bytes.len() / stride {
            return;
        }
        let mut pixels = Vec::with_capacity(row_size * height);
        for row in bytes.chunks_exact(stride).take(height) {
            pixels.extend_from_slice(&row[..row_size]);
        }
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        if let Some(image) = RgbaImage::from_raw(width as u32, height as u32, pixels) {
            self.0.put(image);
        }
    }
}
impl SCStreamDelegateTrait for Handler {
    fn did_stop_with_error(&self, _: SCError) {
        self.0.end();
    }
}

pub(super) struct Capture {
    stream: SCStream,
    frames: Arc<Frames>,
}

impl Capture {
    pub(super) fn open(source: &Source) -> Result<Self> {
        let content = SCShareableContent::get().map_err(|_| ErrorKey::CaptureUnavailable)?;
        let (filter, width, height) = match source.kind {
            SourceKind::Display => {
                let display = content
                    .displays()
                    .into_iter()
                    .find(|display| u64::from(display.display_id()) == source.id)
                    .ok_or(ErrorKey::NotFound)?;
                let filter = SCContentFilter::create()
                    .with_display(&display)
                    .with_excluding_windows(&[])
                    .build()
                    .map_err(|_| ErrorKey::CaptureUnavailable)?;
                (filter, display.width() as f64, display.height() as f64)
            }
            SourceKind::Window => {
                let window = content
                    .windows()
                    .into_iter()
                    .find(|window| {
                        u64::from(window.window_id()) == source.id
                            && window.title().as_deref() == Some(&source.title)
                    })
                    .ok_or(ErrorKey::NotFound)?;
                let size = window.frame().size;
                let filter = SCContentFilter::create()
                    .with_window(&window)
                    .build()
                    .map_err(|_| ErrorKey::CaptureUnavailable)?;
                (filter, size.width, size.height)
            }
        };
        let scale = (WIDTH as f64 / width.max(1.0)).min(HEIGHT as f64 / height.max(1.0));
        let config = SCStreamConfiguration::new()
            .with_width((width * scale).round().max(1.0) as u32)
            .with_height((height * scale).round().max(1.0) as u32)
            .with_pixel_format(PixelFormat::BGRA)
            .with_queue_depth(3)
            .with_minimum_frame_interval(&CMTime::new(1, 30));
        let frames = Arc::new(Frames::default());
        let mut stream = SCStream::new_with_delegate(&filter, &config, Handler(frames.clone()))
            .map_err(|_| ErrorKey::CaptureUnavailable)?;
        stream
            .add_output_handler(Handler(frames.clone()), SCStreamOutputType::Screen)
            .map_err(|_| ErrorKey::CaptureUnavailable)?;
        stream
            .start_capture()
            .map_err(|_| ErrorKey::CaptureUnavailable)?;
        Ok(Self { stream, frames })
    }

    pub(super) fn frame(&self, first: bool) -> Result<Option<RgbaImage>> {
        self.frames.take(first)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stream.stop_capture();
    }
}
