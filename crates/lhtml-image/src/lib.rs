//! Images for plugin-xiu-html: an image resource's format, its intrinsic size, and its pixels.
//!
//! # What this crate owns
//!
//! - Recognising a format from the bytes ([`sniff`]: the WHATWG MIME Sniffing standard's
//!   image patterns), since a server's or a file's stated type is often wrong.
//! - Intrinsic sizes read from the header without decoding ([`intrinsic_size`]): layout
//!   needs an image's size long before anything draws it.
//! - Decoding to straight-alpha RGBA8 behind the [`ImageDecoder`] trait, with
//!   [`BuiltinDecoder`] (PNG, over the png crate) behind it, under a pixel limit.
//!
//! # What it must not do
//!
//! - Fetch: bytes come through `lhtml-resource`, which the engine asks.
//! - Draw, scale or colour-manage: the display list names an image and where it goes; Xiu,
//!   or the CLI's rasterizer, draws it.
//! - Decode formats the plan has not chosen yet: JPEG, GIF, WebP, AVIF and SVG are
//!   recognised and, where the header says, sized; they draw as missing until a decoder is
//!   picked (an open decision for T31 and T33).

#![forbid(unsafe_code)]

use std::fmt;
use std::io::Cursor;

/// An image format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Ico,
    Avif,
    Svg,
}

impl ImageFormat {
    pub fn media_type(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Gif => "image/gif",
            ImageFormat::Webp => "image/webp",
            ImageFormat::Bmp => "image/bmp",
            ImageFormat::Ico => "image/x-icon",
            ImageFormat::Avif => "image/avif",
            ImageFormat::Svg => "image/svg+xml",
        }
    }

    /// The format a media type names (parameters ignored, ASCII case-insensitive).
    pub fn from_media_type(media_type: &str) -> Option<ImageFormat> {
        let essence = media_type.split(';').next()?.trim().to_ascii_lowercase();
        Some(match essence.as_str() {
            "image/png" | "image/apng" => ImageFormat::Png,
            "image/jpeg" | "image/jpg" | "image/pjpeg" => ImageFormat::Jpeg,
            "image/gif" => ImageFormat::Gif,
            "image/webp" => ImageFormat::Webp,
            "image/bmp" | "image/x-bmp" => ImageFormat::Bmp,
            "image/x-icon" | "image/vnd.microsoft.icon" => ImageFormat::Ico,
            "image/avif" => ImageFormat::Avif,
            "image/svg+xml" => ImageFormat::Svg,
            _ => return None,
        })
    }
}

/// The format the bytes are, by the WHATWG MIME Sniffing standard's image type pattern
/// table (section 6.1), with AVIF by its `ftyp` brand and SVG by its root element.
pub fn sniff(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageFormat::Png);
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(ImageFormat::Gif);
    }
    if bytes.len() >= 14 && bytes.starts_with(b"RIFF") && &bytes[8..14] == b"WEBPVP" {
        return Some(ImageFormat::Webp);
    }
    if bytes.starts_with(b"BM") {
        return Some(ImageFormat::Bmp);
    }
    if bytes.starts_with(b"\x00\x00\x01\x00") || bytes.starts_with(b"\x00\x00\x02\x00") {
        return Some(ImageFormat::Ico);
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" && matches!(&bytes[8..12], b"avif" | b"avis") {
        return Some(ImageFormat::Avif);
    }
    let head = &bytes[..bytes.len().min(512)];
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with("<svg") || (text.starts_with("<?xml") && text.contains("<svg")) {
        return Some(ImageFormat::Svg);
    }
    None
}

/// An image's natural size in image pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntrinsicSize {
    pub width: u32,
    pub height: u32,
}

fn be16(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}

fn le16(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn le24(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at + 3)?;
    Some(u32::from(s[0]) | (u32::from(s[1]) << 8) | (u32::from(s[2]) << 16))
}

/// The natural size the header states, without decoding (PNG, GIF, JPEG, WebP, BMP).
pub fn intrinsic_size(bytes: &[u8]) -> Option<IntrinsicSize> {
    let (width, height) = match sniff(bytes)? {
        // IHDR is the first chunk
        ImageFormat::Png => (be32(bytes, 16)?, be32(bytes, 20)?),
        // the logical screen descriptor
        ImageFormat::Gif => (le16(bytes, 6)?, le16(bytes, 8)?),
        ImageFormat::Jpeg => jpeg_size(bytes)?,
        ImageFormat::Webp => webp_size(bytes)?,
        ImageFormat::Bmp => {
            let w = i32::from_le_bytes(bytes.get(18..22)?.try_into().ok()?);
            let h = i32::from_le_bytes(bytes.get(22..26)?.try_into().ok()?);
            (w.unsigned_abs(), h.unsigned_abs())
        }
        ImageFormat::Ico | ImageFormat::Avif | ImageFormat::Svg => return None,
    };
    (width > 0 && height > 0).then_some(IntrinsicSize { width, height })
}

/// The size in the first start-of-frame marker.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xff {
            return None;
        }
        let marker = b[i + 1];
        if marker == 0xff {
            i += 1;
            continue;
        }
        let length = be16(b, i + 2)? as usize;
        // SOF0 to SOF15, without DHT (C4), JPG (C8) and DAC (CC)
        if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            return Some((be16(b, i + 7)?, be16(b, i + 5)?));
        }
        i += 2 + length;
    }
    None
}

fn webp_size(b: &[u8]) -> Option<(u32, u32)> {
    match b.get(12..16)? {
        b"VP8X" => Some((le24(b, 24)? + 1, le24(b, 27)? + 1)),
        b"VP8L" => {
            let bits = u32::from_le_bytes(b.get(21..25)?.try_into().ok()?);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8 " => Some((le16(b, 26)? & 0x3fff, le16(b, 28)? & 0x3fff)),
        _ => None,
    }
}

/// Decoded pixels: straight-alpha RGBA8, row after row, no padding.
#[derive(Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl fmt::Debug for DecodedImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecodedImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("pixels", &format_args!("{} bytes", self.pixels.len()))
            .finish()
    }
}

/// Why an image did not decode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The bytes are no image format this crate recognises.
    Unrecognised,
    /// A format recognised but not decoded (yet).
    Unsupported(ImageFormat),
    /// More pixels than the decoder's limit.
    TooLarge { width: u32, height: u32 },
    /// Broken data.
    Invalid(String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Unrecognised => f.write_str("not an image format recognised"),
            DecodeError::Unsupported(format) => write!(f, "{} is not decoded yet", format.media_type()),
            DecodeError::TooLarge { width, height } => write!(f, "{width}x{height} is over the pixel limit"),
            DecodeError::Invalid(why) => write!(f, "broken image data: {why}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// What decodes images.
pub trait ImageDecoder {
    fn decode(&self, bytes: &[u8]) -> Result<DecodedImage, DecodeError>;
}

/// The decoders this crate has: PNG (the first frame of an APNG).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinDecoder {
    /// The most pixels one image may have (4096 x 4096 by default: 64 MiB decoded).
    pub max_pixels: u64,
}

impl Default for BuiltinDecoder {
    fn default() -> Self {
        BuiltinDecoder {
            max_pixels: 4096 * 4096,
        }
    }
}

impl ImageDecoder for BuiltinDecoder {
    fn decode(&self, bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
        let format = sniff(bytes).ok_or(DecodeError::Unrecognised)?;
        if format != ImageFormat::Png {
            return Err(DecodeError::Unsupported(format));
        }
        if let Some(size) = intrinsic_size(bytes)
            && u64::from(size.width) * u64::from(size.height) > self.max_pixels
        {
            return Err(DecodeError::TooLarge {
                width: size.width,
                height: size.height,
            });
        }
        decode_png(bytes)
    }
}

fn decode_png(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    let invalid = |e: png::DecodingError| DecodeError::Invalid(e.to_string());
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(invalid)?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| DecodeError::Invalid("the frame does not fit in memory".to_string()))?;
    let mut buffer = vec![0; size];
    let frame = reader.next_frame(&mut buffer).map_err(invalid)?;
    let (width, height) = (frame.width as usize, frame.height as usize);
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in buffer.chunks(frame.line_size).take(height) {
        match frame.color_type {
            png::ColorType::Rgba => pixels.extend_from_slice(&row[..width * 4]),
            png::ColorType::Rgb => {
                for p in row[..width * 3].chunks(3) {
                    pixels.extend_from_slice(&[p[0], p[1], p[2], 255]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for p in row[..width * 2].chunks(2) {
                    pixels.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
                }
            }
            png::ColorType::Grayscale => {
                for &g in &row[..width] {
                    pixels.extend_from_slice(&[g, g, g, 255]);
                }
            }
            png::ColorType::Indexed => {
                return Err(DecodeError::Invalid("a palette was left unexpanded".to_string()));
            }
        }
    }
    Ok(DecodedImage {
        width: frame.width,
        height: frame.height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn formats_are_sniffed_from_their_bytes() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n...."), Some(ImageFormat::Png));
        assert_eq!(sniff(b"GIF89a"), Some(ImageFormat::Gif));
        assert_eq!(sniff(b"\xff\xd8\xff\xe0"), Some(ImageFormat::Jpeg));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some(ImageFormat::Webp));
        assert_eq!(
            sniff(b"  <svg xmlns='http://www.w3.org/2000/svg'/>"),
            Some(ImageFormat::Svg)
        );
        assert_eq!(sniff(b"<html>"), None);
        assert_eq!(ImageFormat::from_media_type("Image/PNG; x=y"), Some(ImageFormat::Png));
    }

    #[test]
    fn sizes_come_from_headers() {
        let gif = b"GIF89a\x20\x03\x58\x02rest";
        assert_eq!(
            intrinsic_size(gif),
            Some(IntrinsicSize {
                width: 800,
                height: 600
            })
        );
        // SOI, an APP0 of length 4, then SOF0 (precision 8, height 2, width 3)
        let jpeg = b"\xff\xd8\xff\xe0\x00\x04\x00\x00\xff\xc0\x00\x11\x08\x00\x02\x00\x03";
        assert_eq!(intrinsic_size(jpeg), Some(IntrinsicSize { width: 3, height: 2 }));
        let png = png(5, 7, png::ColorType::Grayscale, &[0; 35]);
        assert_eq!(intrinsic_size(&png), Some(IntrinsicSize { width: 5, height: 7 }));
    }

    #[test]
    fn png_decodes_to_rgba() {
        let rgb = png(2, 1, png::ColorType::Rgb, &[255, 0, 0, 0, 0, 255]);
        let image = BuiltinDecoder::default().decode(&rgb).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.pixels, vec![255, 0, 0, 255, 0, 0, 255, 255]);
        let gray = png(1, 2, png::ColorType::GrayscaleAlpha, &[10, 20, 30, 40]);
        let image = BuiltinDecoder::default().decode(&gray).unwrap();
        assert_eq!(image.pixels, vec![10, 10, 10, 20, 30, 30, 30, 40]);
    }

    #[test]
    fn limits_and_unsupported_formats_are_errors() {
        let big = png(4, 4, png::ColorType::Grayscale, &[0; 16]);
        let small = BuiltinDecoder { max_pixels: 15 };
        assert_eq!(small.decode(&big), Err(DecodeError::TooLarge { width: 4, height: 4 }));
        assert_eq!(
            BuiltinDecoder::default().decode(b"GIF89a\x01\x00\x01\x00"),
            Err(DecodeError::Unsupported(ImageFormat::Gif))
        );
        assert_eq!(
            BuiltinDecoder::default().decode(b"nothing"),
            Err(DecodeError::Unrecognised)
        );
        assert!(matches!(
            BuiltinDecoder::default().decode(b"\x89PNG\r\n\x1a\nbroken"),
            Err(DecodeError::Invalid(_))
        ));
    }
}
