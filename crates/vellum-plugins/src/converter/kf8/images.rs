//! Image preparation for KF8 resource records: Kindle-friendly JPEG (JFIF, no EXIF),
//! bounded dimensions and size, cover thumbnail.

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbImage};
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Target size of a resource record (historical Kindle limit).
pub const MAX_IMAGE_BYTES: usize = 127 * 1024;
const MAX_WIDTH: u32 = 1600;
const MAX_HEIGHT: u32 = 2560;
const MIN_LONG_SIDE: u32 = 800;
const THUMB_WIDTH: u32 = 180;
const THUMB_HEIGHT: u32 = 240;
const MAX_THUMB_BYTES: usize = 16 * 1024;
/// Largest side accepted for decoding (untrusted headers may claim 65535×65535).
const MAX_DECODE_SIDE: u32 = 12_000;
/// Largest pixel count accepted for decoding (≈ 40 megapixels).
const MAX_DECODE_PIXELS: u64 = 40_000_000;
/// Memory budget of one decoder.
const MAX_DECODE_ALLOC: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Jpeg,
    Png,
    Gif,
    Other,
}

impl ImageKind {
    pub fn detect(raw: &[u8]) -> Self {
        if raw.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Self::Jpeg
        } else if raw.starts_with(b"\x89PNG\r\n\x1a\n") {
            Self::Png
        } else if raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a") {
            Self::Gif
        } else {
            Self::Other
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Jpeg | Self::Other => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
        }
    }
}

pub struct PreparedImage {
    pub data: Vec<u8>,
    pub kind: ImageKind,
}

/// JFIF APP0 segment right after SOI, and no EXIF (APP1) segment: what Kindle renders reliably.
fn jpeg_is_kindle_safe(raw: &[u8]) -> bool {
    if raw.len() < 12 || raw[2..4] != [0xFF, 0xE0] || &raw[6..11] != b"JFIF\0" {
        return false;
    }
    let mut pos = 2;
    while pos + 4 <= raw.len() && raw[pos] == 0xFF {
        let marker = raw[pos + 1];
        if marker == 0xDA {
            break; // start of scan: no more metadata segments
        }
        if marker == 0xE1 {
            return false;
        }
        let len = usize::from(u16::from_be_bytes([raw[pos + 2], raw[pos + 3]]));
        pos += 2 + len;
    }
    true
}

const JFIF_APP0: &[u8] = b"\xFF\xE0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00";

/// Lossless fix-up of a JPEG: drops APP1 (EXIF/XMP) segments and makes sure a JFIF APP0
/// segment comes first. Returns `None` for CMYK images or unparsable data (re-encode instead).
fn sanitize_jpeg(raw: &[u8]) -> Option<Vec<u8>> {
    let mut segments: Vec<&[u8]> = Vec::new();
    let mut jfif: Option<&[u8]> = None;
    let mut pos = 2;
    loop {
        while raw.get(pos) == Some(&0xFF) && raw.get(pos + 1) == Some(&0xFF) {
            pos += 1;
        }
        if raw.get(pos) != Some(&0xFF) {
            return None;
        }
        let marker = *raw.get(pos + 1)?;
        if marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            segments.push(&raw[pos..pos + 2]);
            pos += 2;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([*raw.get(pos + 2)?, *raw.get(pos + 3)?]));
        let seg = raw.get(pos..pos + 2 + len)?;
        let is_sof = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_sof && seg.get(9) == Some(&4) {
            return None; // CMYK: Kindle renders it badly
        }
        match marker {
            0xE0 if seg.get(4..9) == Some(b"JFIF\0") => {
                jfif.get_or_insert(seg);
            }
            0xE1 => {}
            _ => segments.push(seg),
        }
        pos += 2 + len;
    }
    let mut out = Vec::with_capacity(raw.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    out.extend_from_slice(jfif.unwrap_or(JFIF_APP0));
    for seg in segments {
        out.extend_from_slice(seg);
    }
    out.extend_from_slice(&raw[pos..]);
    Some(out)
}

/// Reader with explicit decoding limits (the defaults are too generous for untrusted input).
fn reader(raw: &[u8]) -> Option<ImageReader<Cursor<&[u8]>>> {
    let mut reader = ImageReader::new(Cursor::new(raw))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODE_SIDE);
    limits.max_image_height = Some(MAX_DECODE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);
    Some(reader)
}

/// Runs an image operation, turning a panic of a third-party decoder/encoder into `None`
/// (one bad image must not abort the whole conversion).
fn guarded<T>(f: impl FnOnce() -> Option<T>) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        tracing::warn!("Image ignorée : le décodeur a paniqué");
        None
    })
}

fn has_rotation(raw: &[u8]) -> bool {
    reader(raw)
        .and_then(|r| r.into_decoder().ok())
        .and_then(|mut d| d.orientation().ok())
        .is_some_and(|o| o != image::metadata::Orientation::NoTransforms)
}

fn decode(raw: &[u8]) -> Option<DynamicImage> {
    let (w, h) = dimensions(raw)?;
    if w == 0
        || h == 0
        || w > MAX_DECODE_SIDE
        || h > MAX_DECODE_SIDE
        || u64::from(w) * u64::from(h) > MAX_DECODE_PIXELS
    {
        tracing::warn!("Image ignorée : dimensions hors limites ({w}×{h})");
        return None;
    }
    let mut decoder = reader(raw)?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    (img.width() > 0 && img.height() > 0).then_some(img)
}

fn dimensions(raw: &[u8]) -> Option<(u32, u32)> {
    reader(raw)?.into_dimensions().ok()
}

/// Flattens transparency on white (JPEG has no alpha channel).
fn to_rgb_on_white(img: &DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb = RgbImage::new(w, h);
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = u32::from(p[3]);
        let blend = |c: u8| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8;
        rgb.put_pixel(x, y, image::Rgb([blend(p[0]), blend(p[1]), blend(p[2])]));
    }
    rgb
}

fn encode_jpeg(rgb: &RgbImage, quality: u8) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    JpegEncoder::new_with_quality(&mut buf, quality)
        .encode_image(rgb)
        .ok()?;
    Some(buf)
}

fn fit(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w <= max_w && h <= max_h {
        return (w, h);
    }
    let scale = f64::min(
        f64::from(max_w) / f64::from(w),
        f64::from(max_h) / f64::from(h),
    );
    (
        ((f64::from(w) * scale).round() as u32).max(1),
        ((f64::from(h) * scale).round() as u32).max(1),
    )
}

/// Re-encodes as JPEG within the size budget: lower quality first, then smaller dimensions.
fn shrink_to_jpeg(img: &DynamicImage) -> Option<Vec<u8>> {
    let (w, h) = fit(img.width(), img.height(), MAX_WIDTH, MAX_HEIGHT);
    let mut current = if (w, h) == (img.width(), img.height()) {
        img.clone()
    } else {
        img.resize_exact(w, h, image::imageops::FilterType::Lanczos3)
    };
    let mut rgb = to_rgb_on_white(&current);
    let mut best = encode_jpeg(&rgb, 90)?;
    for q in [80u8, 70, 60] {
        if best.len() <= MAX_IMAGE_BYTES {
            return Some(best);
        }
        best = encode_jpeg(&rgb, q)?;
    }
    while best.len() > MAX_IMAGE_BYTES && current.width().max(current.height()) > MIN_LONG_SIDE {
        let nw = ((f64::from(current.width()) * 0.85) as u32).max(1);
        let nh = ((f64::from(current.height()) * 0.85) as u32).max(1);
        current = current.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3);
        rgb = to_rgb_on_white(&current);
        best = encode_jpeg(&rgb, 60)?;
    }
    Some(best)
}

/// Prepares an image for a resource record. Returns `None` when the data is not a usable image.
pub fn prepare_image(raw: &[u8]) -> Option<PreparedImage> {
    guarded(|| prepare_image_inner(raw))
}

fn prepare_image_inner(raw: &[u8]) -> Option<PreparedImage> {
    let kind = ImageKind::detect(raw);
    let dims = dimensions(raw);
    let within_dims = dims.is_some_and(|(w, h)| w <= MAX_WIDTH && h <= MAX_HEIGHT);
    let small = raw.len() <= MAX_IMAGE_BYTES;
    match kind {
        ImageKind::Jpeg if small && within_dims && jpeg_is_kindle_safe(raw) => {
            return Some(PreparedImage {
                data: raw.to_vec(),
                kind,
            });
        }
        ImageKind::Jpeg if small && within_dims && !has_rotation(raw) => {
            if let Some(data) = sanitize_jpeg(raw) {
                return Some(PreparedImage { data, kind });
            }
        }
        ImageKind::Png if small && within_dims => {
            return Some(PreparedImage {
                data: raw.to_vec(),
                kind,
            });
        }
        // GIF is not decodable here; Kindle displays it natively
        ImageKind::Gif => {
            return Some(PreparedImage {
                data: raw.to_vec(),
                kind,
            });
        }
        _ => {}
    }
    let img = decode(raw)?;
    let data = shrink_to_jpeg(&img)?;
    Some(PreparedImage {
        data,
        kind: ImageKind::Jpeg,
    })
}

/// Cover thumbnail (≤ 180×240, ≤ 16 KB JPEG) shown by the Kindle library.
pub fn make_thumbnail(raw: &[u8]) -> Option<Vec<u8>> {
    guarded(|| make_thumbnail_inner(raw))
}

fn make_thumbnail_inner(raw: &[u8]) -> Option<Vec<u8>> {
    let img = decode(raw)?;
    let (w, h) = fit(img.width(), img.height(), THUMB_WIDTH, THUMB_HEIGHT);
    let thumb = img.resize_exact(w, h, image::imageops::FilterType::Lanczos3);
    let rgb = to_rgb_on_white(&thumb);
    let mut quality = 90u8;
    loop {
        let data = encode_jpeg(&rgb, quality)?;
        if data.len() <= MAX_THUMB_BYTES || quality <= 30 {
            return Some(data);
        }
        quality -= 10;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([
                (x * 7 % 256) as u8,
                (y * 13 % 256) as u8,
                ((x ^ y) % 256) as u8,
                200,
            ])
        });
        let mut buf = Vec::new();
        DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("png");
        buf
    }

    #[test]
    fn test_small_png_is_kept_and_large_png_becomes_jpeg() {
        let small = png(20, 20);
        let p = prepare_image(&small).expect("small");
        assert_eq!(p.kind, ImageKind::Png);
        assert_eq!(p.data, small);

        let big = png(2400, 1800);
        let p = prepare_image(&big).expect("big");
        assert_eq!(p.kind, ImageKind::Jpeg);
        assert!(jpeg_is_kindle_safe(&p.data), "encoder must write JFIF");
        let (w, h) = dimensions(&p.data).expect("dims");
        assert!(w <= MAX_WIDTH && h <= MAX_HEIGHT);
    }

    #[test]
    fn test_jpeg_exif_is_stripped_losslessly() {
        let rgb = image::RgbImage::from_fn(16, 16, |x, y| {
            image::Rgb([(x * 16) as u8, (y * 16) as u8, 90])
        });
        let jpeg = encode_jpeg(&rgb, 85).expect("jpeg");
        assert!(jpeg_is_kindle_safe(&jpeg));
        // Replace JFIF by an EXIF APP1 segment (no orientation)
        let app0_len = usize::from(u16::from_be_bytes([jpeg[4], jpeg[5]]));
        let mut exif = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x08];
        exif.extend_from_slice(b"Exif\0\0");
        exif.extend_from_slice(&jpeg[4 + app0_len..]);
        assert!(!jpeg_is_kindle_safe(&exif));
        let p = prepare_image(&exif).expect("prepared");
        assert!(jpeg_is_kindle_safe(&p.data));
        assert_eq!(&p.data[2 + JFIF_APP0.len()..], &jpeg[4 + app0_len..]);
    }

    #[test]
    fn test_thumbnail() {
        let t = make_thumbnail(&png(600, 900)).expect("thumb");
        let (w, h) = dimensions(&t).expect("dims");
        assert!(w <= THUMB_WIDTH && h <= THUMB_HEIGHT);
        assert!(t.len() <= MAX_THUMB_BYTES);
    }

    #[test]
    fn test_garbage_is_rejected() {
        assert!(prepare_image(b"not an image").is_none());
    }
}
