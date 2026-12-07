//! Grabs the primary display as a JPEG small enough for a vision model (port of electron/services/capture.ts).

use crate::chat::Capture;
use crate::i18n::t;
use base64::Engine;
use xcap::image::{codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage};

const MAX_WIDTH: u32 = 1280;
const MAX_HEIGHT: u32 = 800;
const JPEG_QUALITY: u8 = 70;
const MAX_BYTES: usize = 350 * 1024;

pub fn capture_screen() -> Result<Capture, String> {
    let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let primary = monitors.iter().find(|m| m.is_primary().unwrap_or(false)).or(monitors.first()).ok_or_else(|| t("Screen capture returned an empty image"))?;
    let image = primary.capture_image().map_err(|e| e.to_string())?;
    if image.width() == 0 || image.height() == 0 {
        return Err(t("Screen capture returned an empty image"));
    }
    let ratio = 1f64.min(MAX_WIDTH as f64 / image.width() as f64).min(MAX_HEIGHT as f64 / image.height() as f64);
    let (width, height) = ((image.width() as f64 * ratio).round() as u32, (image.height() as f64 * ratio).round() as u32);
    let rgb = DynamicImage::ImageRgba8(image).to_rgb8();
    let resized = if ratio < 1.0 { xcap::image::imageops::resize(&rgb, width, height, FilterType::Triangle) } else { rgb };
    let encode = |quality: u8| -> Result<Vec<u8>, String> {
        let mut out = vec![];
        JpegEncoder::new_with_quality(&mut out, quality).encode_image(&resized).map_err(|e| e.to_string())?;
        Ok(out)
    };
    let mut quality = JPEG_QUALITY;
    let mut jpeg = encode(quality)?;
    while jpeg.len() > MAX_BYTES && quality > 35 {
        quality -= 10;
        jpeg = encode(quality)?;
    }
    Ok(Capture { base64: base64::engine::general_purpose::STANDARD.encode(&jpeg), width, height })
}
