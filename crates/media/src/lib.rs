//! Image processing for uploads.
//!
//! The server never trusts what the client sends: every upload is identified
//! by its actual bytes (not its file name or MIME header), decoded within
//! strict memory limits, rotated according to its EXIF orientation, resized,
//! and re-encoded as WebP. Re-encoding also discards all metadata (EXIF, GPS
//! location, camera details).
//!
//! The same decoding and cropping code also runs in the browser, compiled to
//! WebAssembly (see the `althing-wasm` crate), with the `encode` feature off.
//!
//! These functions are CPU-heavy and synchronous: call them from
//! `tokio::task::spawn_blocking`, never directly on the async runtime.

use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

/// Largest accepted upload, in bytes.
pub const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

/// Largest accepted image dimension, in pixels.
const MAX_DIMENSION: u32 = 8_000;

/// WebP quality (0–100). 82 is visually lossless for photos at a fraction of the size.
#[cfg(feature = "encode")]
const WEBP_QUALITY: f32 = 82.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// Square profile picture.
    Avatar,
    /// 3:1 profile header.
    Banner,
}

impl ImageKind {
    /// Output size in pixels (width, height).
    #[must_use]
    pub const fn dimensions(self) -> (u32, u32) {
        match self {
            Self::Avatar => (400, 400),
            Self::Banner => (1500, 500),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("the file is larger than 10 MB")]
    TooLarge,
    #[error("only JPEG, PNG, WebP and GIF images are supported")]
    UnsupportedFormat,
    #[error("the image is too large (max {MAX_DIMENSION}×{MAX_DIMENSION} pixels)")]
    DimensionsTooLarge,
    #[error("the image couldn't be read; it may be damaged")]
    Corrupt(#[source] image::ImageError),
    #[error("the image couldn't be encoded")]
    Encode,
}

/// A processed image ready to be written to disk.
#[cfg(feature = "encode")]
#[derive(Debug)]
pub struct ProcessedImage {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[cfg(feature = "encode")]
impl ProcessedImage {
    pub const EXTENSION: &'static str = "webp";
}

/// Validates, normalizes and re-encodes an uploaded image for `kind`.
///
/// The image is scaled to cover the target size and center-cropped. The
/// browser usually sends an already-cropped image, in which case the crop
/// is a no-op.
#[cfg(feature = "encode")]
pub fn process(input: &[u8], kind: ImageKind) -> Result<ProcessedImage, MediaError> {
    let image = decode(input)?;
    let (width, height) = kind.dimensions();
    let resized = image.resize_to_fill(width, height, image::imageops::FilterType::Lanczos3);
    encode_webp(&resized)
}

/// Longest edge of the full-size variant of a post image.
pub const POST_FULL_EDGE: u32 = 2048;
/// Longest edge of the variant shown in feeds (sharp on 2× screens at feed width).
pub const POST_FEED_EDGE: u32 = 1080;

/// An image attached to a post: two size variants plus a blurhash
/// placeholder the client paints while the real image loads.
#[cfg(feature = "encode")]
#[derive(Debug)]
pub struct PostImage {
    pub full: ProcessedImage,
    pub feed: ProcessedImage,
    pub blurhash: String,
}

/// Validates and re-encodes a post image. The aspect ratio is kept; images
/// are only ever scaled down.
#[cfg(feature = "encode")]
pub fn process_post_image(input: &[u8]) -> Result<PostImage, MediaError> {
    let image = decode(input)?;
    let full = fit_within(&image, POST_FULL_EDGE);
    let feed = fit_within(&full, POST_FEED_EDGE);
    let blurhash = blurhash_of(&feed)?;
    Ok(PostImage {
        full: encode_webp(&full)?,
        feed: encode_webp(&feed)?,
        blurhash,
    })
}

/// Longest edge of a story image (a phone screen, 1080×1920, at most).
pub const STORY_EDGE: u32 = 1920;

/// A story photo: one variant and its blurhash.
#[cfg(feature = "encode")]
#[derive(Debug)]
pub struct StoryImage {
    pub image: ProcessedImage,
    pub blurhash: String,
}

/// Longest edge of a link preview's image (cards are at most ~600 px wide).
pub const PREVIEW_EDGE: u32 = 1200;

/// Re-encodes a link preview's image (fetched from another site, so it gets
/// the same validation as an upload).
#[cfg(feature = "encode")]
pub fn process_preview_image(input: &[u8]) -> Result<ProcessedImage, MediaError> {
    encode_webp(&fit_within(&decode(input)?, PREVIEW_EDGE))
}

/// Validates and re-encodes a story photo, keeping its aspect ratio (the
/// viewer letterboxes what isn't 9:16).
#[cfg(feature = "encode")]
pub fn process_story_image(input: &[u8]) -> Result<StoryImage, MediaError> {
    let image = fit_within(&decode(input)?, STORY_EDGE);
    let blurhash = blurhash_of(&image)?;
    Ok(StoryImage {
        image: encode_webp(&image)?,
        blurhash,
    })
}

/// Scales `image` down so its longest edge is at most `edge` pixels.
#[cfg(feature = "encode")]
fn fit_within(image: &DynamicImage, edge: u32) -> DynamicImage {
    if image.width().max(image.height()) <= edge {
        image.clone()
    } else {
        image.resize(edge, edge, image::imageops::FilterType::Lanczos3)
    }
}

/// A 4×3 component blurhash, computed from a 32 px thumbnail (the hash only
/// keeps low frequencies, so a tiny input gives the same result much faster).
#[cfg(feature = "encode")]
fn blurhash_of(image: &DynamicImage) -> Result<String, MediaError> {
    let thumb = image.thumbnail(32, 32).to_rgba8();
    let (width, height) = thumb.dimensions();
    let (x, y) = if width >= height { (4, 3) } else { (3, 4) };
    blurhash::encode(x, y, width, height, thumb.as_raw()).map_err(|_| MediaError::Encode)
}

/// A crop rectangle in fractions (0.0–1.0) of the upright image's width and
/// height, so it doesn't depend on the resolution the user previewed at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Crops `image` to `rect`, clamped to the image bounds.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn crop(image: &DynamicImage, rect: CropRect) -> DynamicImage {
    let (w, h) = (f64::from(image.width()), f64::from(image.height()));
    let clamp = |v: f64| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };

    let x = (clamp(rect.x) * w).round() as u32;
    let y = (clamp(rect.y) * h).round() as u32;
    let width =
        ((clamp(rect.width) * w).round() as u32).clamp(1, image.width().saturating_sub(x).max(1));
    let height =
        ((clamp(rect.height) * h).round() as u32).clamp(1, image.height().saturating_sub(y).max(1));
    image.crop_imm(x, y, width, height)
}

/// Decodes untrusted bytes into an upright image.
pub fn decode(input: &[u8]) -> Result<DynamicImage, MediaError> {
    if input.len() > MAX_UPLOAD_BYTES {
        return Err(MediaError::TooLarge);
    }

    let format = image::guess_format(input).map_err(|_| MediaError::UnsupportedFormat)?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif
    ) {
        return Err(MediaError::UnsupportedFormat);
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(512 * 1024 * 1024);

    let mut reader = ImageReader::with_format(Cursor::new(input), format);
    reader.limits(limits);

    let mut decoder = reader.into_decoder().map_err(map_decode_error)?;
    let orientation = decoder.orientation().map_err(map_decode_error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(map_decode_error)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn map_decode_error(error: image::ImageError) -> MediaError {
    match error {
        image::ImageError::Limits(_) => MediaError::DimensionsTooLarge,
        image::ImageError::Unsupported(_) => MediaError::UnsupportedFormat,
        other => MediaError::Corrupt(other),
    }
}

#[cfg(feature = "encode")]
fn encode_webp(image: &DynamicImage) -> Result<ProcessedImage, MediaError> {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let encoded = webp::Encoder::from_rgba(rgba.as_raw(), width, height)
        .encode_simple(false, WEBP_QUALITY)
        .map_err(|_| MediaError::Encode)?;
    Ok(ProcessedImage {
        bytes: encoded.to_vec(),
        width,
        height,
    })
}

#[cfg(all(test, feature = "encode"))]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb};

    fn sample_png(width: u32, height: u32) -> Vec<u8> {
        let buffer = ImageBuffer::from_fn(width, height, |x, y| {
            Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(buffer)
            .write_to(&mut out, ImageFormat::Png)
            .expect("encode png");
        out.into_inner()
    }

    #[test]
    fn post_image_keeps_aspect_and_makes_variants() {
        let result = process_post_image(&sample_png(3000, 1500)).expect("process");
        assert_eq!((result.full.width, result.full.height), (2048, 1024));
        assert_eq!((result.feed.width, result.feed.height), (1080, 540));
        assert_eq!(result.blurhash.len(), 6 + 2 * (4 * 3 - 1));
    }

    #[test]
    fn small_post_image_is_not_upscaled() {
        let result = process_post_image(&sample_png(300, 200)).expect("process");
        assert_eq!((result.full.width, result.full.height), (300, 200));
        assert_eq!((result.feed.width, result.feed.height), (300, 200));
    }

    #[test]
    fn avatar_is_square_webp() {
        let result = process(&sample_png(900, 600), ImageKind::Avatar).expect("process");
        assert_eq!((result.width, result.height), (400, 400));
        assert_eq!(&result.bytes[0..4], b"RIFF");
        assert_eq!(&result.bytes[8..12], b"WEBP");
    }

    #[test]
    fn banner_is_three_to_one() {
        let result = process(&sample_png(1200, 1200), ImageKind::Banner).expect("process");
        assert_eq!((result.width, result.height), (1500, 500));
    }

    #[test]
    fn rejects_non_images() {
        assert!(matches!(
            process(b"<svg onload=alert(1)>", ImageKind::Avatar),
            Err(MediaError::UnsupportedFormat)
        ));
    }

    #[test]
    fn crop_uses_fractions_and_clamps() {
        let image = decode(&sample_png(1000, 500)).unwrap();
        let cropped = crop(
            &image,
            CropRect {
                x: 0.25,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            },
        );
        assert_eq!((cropped.width(), cropped.height()), (500, 500));

        let clamped = crop(
            &image,
            CropRect {
                x: 0.9,
                y: 0.9,
                width: 5.0,
                height: f64::NAN,
            },
        );
        assert_eq!((clamped.width(), clamped.height()), (100, 1));
    }

    #[test]
    fn rejects_truncated_image() {
        let png = sample_png(64, 64);
        assert!(process(&png[..png.len() / 2], ImageKind::Avatar).is_err());
    }
}
