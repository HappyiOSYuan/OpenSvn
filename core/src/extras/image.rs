// Image comparison backend: both sides of an image as bytes + facts. OpenSvn original code.
//
// The pixel difference is the frontend's (canvas); this reads the two sides (working file, BASE, a
// revision of the file, a repository URL at a revision), tells what the bytes really are (by the
// file header, not by the name), reads the size from the header (also for formats the app cannot
// show, like PSD) and shrinks very large images so the webview can take them.

use std::io::Cursor;

use serde::{Deserialize, Serialize};

use crate::repo::base64_encode;
use crate::svn::error::CommandError;

/// An image with a side longer than this, or a file bigger than `MAX_BYTES`, is returned shrunk.
pub const MAX_EDGE: u32 = 4096;
pub const MAX_BYTES: usize = 40 * 1024 * 1024;
/// A file that is big but not wide is shrunk to this edge.
const HEAVY_EDGE: u32 = 2048;

/// What the bytes are, by their header: `png`, `jpeg`, `gif`, `webp`, `bmp`, `ico`, `svg`, `psd`,
/// `tiff` or `unknown`.
pub fn detect_format(data: &[u8]) -> &'static str {
    let starts = |magic: &[u8]| data.starts_with(magic);
    if starts(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "png"
    } else if starts(&[0xFF, 0xD8, 0xFF]) {
        "jpeg"
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        "gif"
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "webp"
    } else if starts(b"BM") && data.len() > 14 {
        "bmp"
    } else if starts(&[0, 0, 1, 0]) && data.len() > 6 {
        "ico"
    } else if starts(b"8BPS") {
        "psd"
    } else if starts(&[b'I', b'I', 0x2A, 0]) || starts(&[b'M', b'M', 0, 0x2A]) {
        "tiff"
    } else if looks_like_svg(data) {
        "svg"
    } else {
        "unknown"
    }
}

fn looks_like_svg(data: &[u8]) -> bool {
    let head = &data[..data.len().min(2048)];
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}');
    text.contains("<svg") && (text.trim_start().starts_with('<'))
}

/// The format a file name claims (`jpg` is `jpeg`), None for names that say nothing about images.
pub fn format_of_name(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "png",
        "jpg" | "jpeg" | "jpe" | "jfif" => "jpeg",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        "ico" => "ico",
        "svg" => "svg",
        "psd" => "psd",
        "tif" | "tiff" => "tiff",
        _ => return None,
    })
}

pub fn mime_of(format: &str) -> Option<&'static str> {
    Some(match format {
        "png" => "image/png",
        "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// Formats the app shows (and the pure Rust decoders can read).
fn decodable(format: &str) -> bool {
    matches!(format, "png" | "jpeg" | "gif" | "webp" | "bmp" | "ico")
}

/// Width and height from the header (PSD by hand, SVG from its root element, the rest by the decoder).
pub fn dimensions(data: &[u8], format: &str) -> Option<(u32, u32)> {
    match format {
        "psd" if data.len() >= 22 => {
            let h = u32::from_be_bytes(data[14..18].try_into().ok()?);
            let w = u32::from_be_bytes(data[18..22].try_into().ok()?);
            Some((w, h))
        }
        "svg" => svg_size(&String::from_utf8_lossy(&data[..data.len().min(8192)])),
        "tiff" => None,
        f if decodable(f) => image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?.into_dimensions().ok(),
        _ => None,
    }
}

fn svg_size(text: &str) -> Option<(u32, u32)> {
    let start = text.find("<svg")?;
    let tag_end = text[start..].find('>').map(|e| start + e)?;
    let tag = &text[start..tag_end];
    let attr = |name: &str| -> Option<String> {
        let mut from = 0;
        while let Some(pos) = tag[from..].find(name) {
            let at = from + pos;
            let before = tag[..at].chars().last();
            let rest = tag[at + name.len()..].trim_start();
            if before.is_some_and(|c| c.is_whitespace()) && rest.starts_with('=') {
                let rest = rest[1..].trim_start();
                let quote = rest.chars().next().filter(|q| *q == '"' || *q == '\'')?;
                let body = &rest[1..];
                return body.find(quote).map(|e| body[..e].to_string());
            }
            from = at + name.len();
        }
        None
    };
    let number = |s: &str| -> Option<u32> {
        let t: String = s.trim().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        t.parse::<f64>().ok().filter(|v| *v >= 1.0).map(|v| v.round() as u32)
    };
    let w = attr("width").filter(|v| !v.contains('%')).and_then(|v| number(&v));
    let h = attr("height").filter(|v| !v.contains('%')).and_then(|v| number(&v));
    if let (Some(w), Some(h)) = (w, h) {
        return Some((w, h));
    }
    let vb = attr("viewBox")?;
    let parts: Vec<f64> = vb.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
    (parts.len() == 4 && parts[2] >= 1.0 && parts[3] >= 1.0).then(|| (parts[2].round() as u32, parts[3].round() as u32))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ImageSide {
    /// False when the file did not exist on this side (a new or deleted image).
    pub present: bool,
    /// What the header says it is (see `detect_format`).
    pub format: String,
    /// What the file name claims, when it claims an image format.
    pub name_format: Option<String>,
    /// The name says one format and the header another (a PNG saved under a .jpg name).
    pub format_mismatch: bool,
    /// Size of the file in bytes.
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// The app can show it (PNG, JPEG, GIF, WebP, SVG, BMP, ICO).
    pub previewable: bool,
    /// `base64` holds a smaller picture than the file.
    pub resized: bool,
    pub shown_width: Option<u32>,
    pub shown_height: Option<u32>,
    pub mime: Option<String>,
    /// The picture, base64 (the file as it is, or the shrunk one). None when it cannot be shown.
    pub base64: Option<String>,
}

impl ImageSide {
    fn absent() -> ImageSide {
        ImageSide {
            present: false,
            format: "unknown".into(),
            name_format: None,
            format_mismatch: false,
            size: 0,
            width: None,
            height: None,
            previewable: false,
            resized: false,
            shown_width: None,
            shown_height: None,
            mime: None,
            base64: None,
        }
    }
}

/// Shrink `data` so that its longer side is at most `edge`. PNG-encodes, except JPEG stays JPEG.
fn shrink(data: &[u8], format: &str, edge: u32) -> Result<(Vec<u8>, &'static str, u32, u32), CommandError> {
    let img = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| CommandError::other(format!("无法读取图片：{e}")))?
        .decode()
        .map_err(|e| CommandError::other(format!("无法解码图片：{e}")))?;
    let small = img.resize(edge, edge, image::imageops::FilterType::Triangle);
    let (w, h) = (small.width(), small.height());
    let mut out = Vec::new();
    if format == "jpeg" {
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
        small.to_rgb8().write_with_encoder(enc).map_err(|e| CommandError::other(format!("无法编码图片：{e}")))?;
        Ok((out, "image/jpeg", w, h))
    } else {
        small.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| CommandError::other(format!("无法编码图片：{e}")))?;
        Ok((out, "image/png", w, h))
    }
}

/// The facts and the picture of one side. `name` is the file name (for the name/header check).
pub fn describe(name: &str, data: &[u8]) -> Result<ImageSide, CommandError> {
    let format = detect_format(data);
    let name_format = format_of_name(name);
    let dims = dimensions(data, format);
    let mut side = ImageSide {
        present: true,
        format: format.to_string(),
        name_format: name_format.map(str::to_string),
        format_mismatch: name_format.is_some_and(|n| format != "unknown" && n != format),
        size: data.len() as u64,
        width: dims.map(|d| d.0),
        height: dims.map(|d| d.1),
        previewable: decodable(format) || format == "svg",
        resized: false,
        shown_width: dims.map(|d| d.0),
        shown_height: dims.map(|d| d.1),
        mime: mime_of(format).map(str::to_string),
        base64: None,
    };
    if !side.previewable {
        return Ok(side);
    }
    let too_wide = dims.is_some_and(|(w, h)| w > MAX_EDGE || h > MAX_EDGE);
    let too_heavy = data.len() > MAX_BYTES;
    if (too_wide || too_heavy) && decodable(format) {
        let edge = if too_wide { MAX_EDGE } else { HEAVY_EDGE };
        let (bytes, mime, w, h) = shrink(data, format, edge)?;
        side.resized = true;
        side.shown_width = Some(w);
        side.shown_height = Some(h);
        side.mime = Some(mime.to_string());
        side.base64 = Some(base64_encode(&bytes));
    } else if too_heavy {
        // A huge SVG: the webview would choke on it as well; show the facts only.
        side.previewable = false;
    } else {
        side.base64 = Some(base64_encode(data));
    }
    Ok(side)
}

/// Where one side of the comparison comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The file in the working copy as it is on disk.
    Working,
    /// The pristine copy (`svn cat -r BASE`).
    Base,
    /// The file at a revision (found through the working copy's URL for it).
    Revision(u64),
    /// A repository address at a revision (HEAD without one).
    Url { url: String, rev: Option<u64> },
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Number(u64),
            Text(String),
            Url { url: String, rev: Option<u64> },
        }
        match Raw::deserialize(d)? {
            Raw::Number(n) => Ok(Source::Revision(n)),
            Raw::Url { url, rev } => Ok(Source::Url { url, rev }),
            Raw::Text(t) if t.eq_ignore_ascii_case("WORKING") => Ok(Source::Working),
            Raw::Text(t) if t.eq_ignore_ascii_case("BASE") => Ok(Source::Base),
            Raw::Text(t) => t.trim_start_matches(['r', 'R']).parse().map(Source::Revision).map_err(|_| serde::de::Error::custom(format!("不认识的图片来源：{t}"))),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ImageVersions {
    pub left: ImageSide,
    pub right: ImageSide,
    /// Both sides exist and are different formats (a PNG that became a JPEG).
    pub formats_differ: bool,
    /// The file's name (the last part of the path).
    pub name: String,
}

pub fn assemble(name: &str, left: Option<Vec<u8>>, right: Option<Vec<u8>>) -> Result<ImageVersions, CommandError> {
    let side = |data: Option<Vec<u8>>| match data {
        Some(bytes) => describe(name, &bytes),
        None => Ok(ImageSide::absent()),
    };
    let left = side(left)?;
    let right = side(right)?;
    let formats_differ = left.present && right.present && left.format != right.format;
    Ok(ImageVersions { left, right, formats_differ, name: name.to_string() })
}

#[cfg(test)]
pub(crate) mod tests_support {
    /// A one-colour picture (tests).
    pub fn solid(w: u32, h: u32, rgba: [u8; 4]) -> ::image::DynamicImage {
        ::image::DynamicImage::ImageRgba8(::image::RgbaImage::from_pixel(w, h, ::image::Rgba(rgba)))
    }
}
