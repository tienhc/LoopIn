use crate::{
    db::{media, validation},
    model::{ErrorKey, IpcError, Result, SavedImage},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use uuid::Uuid;

pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

pub fn detect_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

pub fn write_image(images_dir: &Path, bytes: &[u8]) -> Result<SavedImage> {
    if bytes.is_empty() {
        return Err(ErrorKey::InvalidInput.into());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(IpcError::limit(MAX_IMAGE_BYTES as u64));
    }
    let ext = detect_image_ext(bytes).ok_or(ErrorKey::UnsupportedMedia)?;
    let root = media::checked_root(images_dir).map_err(|_| ErrorKey::DiskIo)?;
    let file_name = format!("{}.{ext}", Uuid::new_v4());
    let path = root.join(&file_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| ErrorKey::DiskIo)?;
    if file.write_all(bytes).is_err() || file.sync_data().is_err() {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(ErrorKey::DiskIo.into());
    }
    Ok(SavedImage {
        markdown_url: format!("loopin-image:{file_name}"),
        file_name,
    })
}

pub fn import_path(images_dir: &Path, path: &Path) -> Result<SavedImage> {
    let metadata = fs::symlink_metadata(path).map_err(|_| ErrorKey::DiskIo)?;
    if !metadata.is_file() || media::is_link(&metadata) {
        return Err(ErrorKey::InvalidInput.into());
    }
    if metadata.len() > MAX_IMAGE_BYTES as u64 {
        return Err(IpcError::limit(MAX_IMAGE_BYTES as u64));
    }
    let file = File::open(path).map_err(|_| ErrorKey::DiskIo)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ErrorKey::DiskIo)?;
    write_image(images_dir, &bytes)
}

pub fn image_name(uri: &str) -> Option<&str> {
    let name = uri.strip_prefix("loopin-image:")?;
    let (stem, ext) = name.rsplit_once('.')?;
    validation::id(stem).ok()?;
    matches!(ext, "png" | "jpg" | "gif" | "webp").then_some(name)
}

pub fn references(notes: &str) -> Vec<String> {
    use pulldown_cmark::{Event, Parser, Tag};
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for event in Parser::new(notes) {
        if let Event::Start(Tag::Image { dest_url, .. }) = event {
            if image_name(&dest_url).is_some() && seen.insert(dest_url.to_string()) {
                found.push(dest_url.into_string());
            }
        }
    }
    found
}

#[cfg(feature = "native-images")]
pub fn preview(images_dir: &Path, uri: &str) -> Result<(u32, u32, Vec<u8>)> {
    let name = image_name(uri).ok_or(ErrorKey::InvalidInput)?;
    let path = media::checked_path(images_dir, name).map_err(|_| ErrorKey::DiskIo)?;
    let file = File::open(path).map_err(|_| ErrorKey::DiskIo)?;
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ErrorKey::DiskIo)?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(IpcError::limit(MAX_IMAGE_BYTES as u64));
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| ErrorKey::UnsupportedMedia)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|_| ErrorKey::UnsupportedMedia)?;
    let pixels = if decoded.width() > 1024 || decoded.height() > 768 {
        decoded.thumbnail(1024, 768).into_rgba8()
    } else {
        decoded.into_rgba8()
    };
    let (width, height) = pixels.dimensions();
    Ok((width, height, pixels.into_raw()))
}

#[cfg(feature = "native-images")]
#[derive(Debug, Clone)]
pub enum ClipboardContent {
    Image(SavedImage),
    Text(String),
}

#[cfg(feature = "native-images")]
pub fn paste(images_dir: &Path) -> Result<ClipboardContent> {
    let mut clipboard = arboard::Clipboard::new().map_err(|_| ErrorKey::DiskIo)?;
    match clipboard.get_image() {
        Ok(image) => {
            if image.width > 8192 || image.height > 8192 || image.bytes.len() > 128 * 1024 * 1024 {
                return Err(IpcError::limit(MAX_IMAGE_BYTES as u64));
            }
            let pixels = image::RgbaImage::from_raw(
                image.width as u32,
                image.height as u32,
                image.bytes.into_owned(),
            )
            .ok_or(ErrorKey::InvalidInput)?;
            let mut encoded = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(pixels)
                .write_to(&mut encoded, image::ImageFormat::Png)
                .map_err(|_| ErrorKey::UnsupportedMedia)?;
            write_image(images_dir, encoded.get_ref()).map(ClipboardContent::Image)
        }
        Err(_) => match clipboard.get_text() {
            Ok(text) => Ok(ClipboardContent::Text(text)),
            Err(arboard::Error::ContentNotAvailable) => Err(ErrorKey::Cancelled.into()),
            Err(_) => Err(ErrorKey::DiskIo.into()),
        },
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_local_uuid_image_references_are_resolved() {
        let valid = "loopin-image:00000000-0000-4000-8000-000000000001.png";
        let notes = format!("![one]({valid})\n![two]({valid})\n![remote](https://example.com/image.png)\n![invalid](loopin-image:../secret.png)");
        assert_eq!(references(&notes), vec![valid]);
        assert!(image_name("loopin-image:../secret.png").is_none());
        assert!(image_name("https://example.com/image.png").is_none());
    }

    #[cfg(feature = "native-images")]
    #[test]
    fn native_preview_reads_the_existing_local_image_format() {
        let dir = tempfile::tempdir().unwrap();
        let image = image::RgbaImage::from_pixel(16, 10, image::Rgba([40, 120, 200, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let saved = write_image(dir.path(), bytes.get_ref()).unwrap();
        let (width, height, pixels) = preview(dir.path(), &saved.markdown_url).unwrap();
        assert_eq!((width, height), (16, 10));
        assert_eq!(&pixels[..4], &[40, 120, 200, 255]);
    }

    #[test]
    fn detects_supported_image_magic_bytes_and_rejects_others() {
        assert_eq!(detect_image_ext(b"\x89PNG\r\n\x1a\nxxxx"), Some("png"));
        assert_eq!(detect_image_ext(b"\xFF\xD8\xFF\xE0data"), Some("jpg"));
        assert_eq!(detect_image_ext(b"GIF89a..."), Some("gif"));
        assert_eq!(detect_image_ext(b"RIFF1234WEBPdata"), Some("webp"));
        assert_eq!(detect_image_ext(b"<svg></svg>"), None);
        assert_eq!(detect_image_ext(b"<html></html>"), None);
        assert_eq!(detect_image_ext(b"RIFF1234WAVEfmt "), None);
    }

    #[test]
    fn write_image_validates_payload_and_persists_with_uuid_filename() {
        let dir = tempfile::tempdir().unwrap();
        let images = dir.path().join("images");
        fs::create_dir_all(&images).unwrap();

        let png = b"\x89PNG\r\n\x1a\nfake-png-payload";
        let saved = write_image(&images, png).unwrap();
        assert!(saved.file_name.ends_with(".png"));
        assert_eq!(
            saved.markdown_url,
            format!("loopin-image:{}", saved.file_name)
        );
        assert_eq!(fs::read(images.join(&saved.file_name)).unwrap(), png);

        let err = write_image(&images, b"<svg/>").unwrap_err();
        assert_eq!(json!(err)["messageKey"], "unsupported_media");

        let big = vec![0xFF; MAX_IMAGE_BYTES + 1];
        let err = write_image(&images, &big).unwrap_err();
        assert_eq!(json!(err)["messageKey"], "limit_exceeded");
    }
}
