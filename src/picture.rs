//! Image previews.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use ratatui::layout::Size;
use ratatui_image::Resize;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::Protocol;

use crate::text;

const MAX_BYTES: u64 = 30 * 1024 * 1024;
const MAX_SIDE: u32 = 12_000;
const MAX_MEMORY: u64 = 256 * 1024 * 1024;

pub fn is_image(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        [
            "png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff", "ico",
        ]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// Returns a line that describes the image, and the image scaled to fit `area`.
pub fn load(path: &Path, area: Size, picker: &Picker) -> io::Result<(String, Protocol)> {
    let bytes = fs::metadata(path)?.len();
    if bytes > MAX_BYTES {
        return Err(io::Error::other("image file is too large"));
    }
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);
    let jpeg = reader.format() == Some(ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().map_err(io::Error::other)?;
    if decoder.total_bytes() > MAX_MEMORY {
        return Err(io::Error::other("image is too large"));
    }
    let orientation = decoder.orientation().map_err(io::Error::other)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(io::Error::other)?;
    image.apply_orientation(orientation);
    let mut info = format!(
        "{} x {} px, {}",
        image.width(),
        image.height(),
        text::size(bytes)
    );
    // The JPEG decoder accepts a cut file without an error.
    if jpeg && !ends_like_a_jpeg(path)? {
        info.push_str(", may be incomplete");
    }
    let protocol = picker
        .new_protocol(image, area, Resize::Fit(None))
        .map_err(io::Error::other)?;
    Ok((info, protocol))
}

/// Looks for the end marker, after which there can be zero padding.
fn ends_like_a_jpeg(path: &Path) -> io::Result<bool> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(4096)))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    let used = tail
        .iter()
        .rposition(|&b| b != 0)
        .map_or(0, |last| last + 1);
    Ok(tail[..used].ends_with(&[0xFF, 0xD9]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 40 x 20 JPEG whose EXIF data says "rotate 90 degrees".
    fn rotated_jpeg(path: &Path) -> Vec<u8> {
        image::RgbImage::new(40, 20).save(path).unwrap();
        let plain = fs::read(path).unwrap();
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, exif.len() as u8 + 2];
        bytes.extend_from_slice(exif);
        bytes.extend_from_slice(&plain[2..]);
        fs::write(path, &bytes).unwrap();
        bytes
    }

    #[test]
    fn rotates_and_flags_a_cut_jpeg() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("photo.jpg");
        let bytes = rotated_jpeg(&path);
        let info = |path: &Path| {
            load(path, Size::new(20, 10), &Picker::halfblocks())
                .unwrap()
                .0
        };
        assert!(info(&path).starts_with("20 x 40 px"));
        assert!(!info(&path).contains("incomplete"));
        fs::write(&path, &bytes[..bytes.len() - 2]).unwrap();
        assert!(info(&path).ends_with("may be incomplete"));
    }
}
