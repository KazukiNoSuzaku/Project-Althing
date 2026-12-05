//! Image preparation in the browser, compiled to WebAssembly.
//!
//! Before an avatar or banner is uploaded, the browser runs this code to:
//! * decode the photo and turn it upright (EXIF orientation),
//! * crop it to the rectangle the user chose,
//! * scale it down to the size the server stores, and
//! * re-encode it, which also strips EXIF metadata such as GPS location.
//!
//! A 6 MB phone photo becomes a ~100 KB upload, so uploads are fast even on
//! slow connections. The server still validates and re-encodes everything;
//! this is an optimization, not a security boundary.

use std::io::Cursor;

use althing_media::{CropRect, crop, decode};
use image::{
    DynamicImage, ImageFormat,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    imageops::FilterType,
};
use wasm_bindgen::prelude::*;

/// JPEG quality for the upload. High, because the server re-encodes it once more.
const JPEG_QUALITY: u8 = 90;

/// The result of [`prepare_image`].
#[wasm_bindgen]
pub struct PreparedImage {
    bytes: Vec<u8>,
    mime: String,
    width: u32,
    height: u32,
}

#[wasm_bindgen]
impl PreparedImage {
    /// The encoded image (copied into a JS `Uint8Array`).
    #[wasm_bindgen(getter)]
    pub fn bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    /// `image/jpeg`, or `image/png` when the image has transparency.
    #[wasm_bindgen(getter)]
    pub fn mime(&self) -> String {
        self.mime.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[wasm_bindgen(getter)]
    pub fn height(&self) -> u32 {
        self.height
    }
}

/// Decodes `input`, crops it to the given fractions of the upright image,
/// resizes it to exactly `out_width`×`out_height`, and re-encodes it.
///
/// Throws a JS `Error` with a user-friendly message if the file can't be read.
#[wasm_bindgen(js_name = prepareImage)]
#[allow(clippy::too_many_arguments)]
pub fn prepare_image(
    input: &[u8],
    crop_x: f64,
    crop_y: f64,
    crop_width: f64,
    crop_height: f64,
    out_width: u32,
    out_height: u32,
) -> Result<PreparedImage, JsError> {
    let image = decode(input).map_err(|error| JsError::new(&error.to_string()))?;
    let cropped = crop(
        &image,
        CropRect {
            x: crop_x,
            y: crop_y,
            width: crop_width,
            height: crop_height,
        },
    );
    let resized = cropped.resize_exact(out_width.max(1), out_height.max(1), FilterType::Lanczos3);
    encode(&resized).map_err(|error| JsError::new(&error))
}

fn encode(image: &DynamicImage) -> Result<PreparedImage, String> {
    let mut out = Cursor::new(Vec::new());
    let mime = if image.color().has_alpha() {
        image
            .write_with_encoder(PngEncoder::new(&mut out))
            .map_err(|e| e.to_string())?;
        ImageFormat::Png.to_mime_type()
    } else {
        image
            .to_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY))
            .map_err(|e| e.to_string())?;
        ImageFormat::Jpeg.to_mime_type()
    };
    Ok(PreparedImage {
        bytes: out.into_inner(),
        mime: mime.to_owned(),
        width: image.width(),
        height: image.height(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_resizes_and_reencodes_as_jpeg() {
        let source = DynamicImage::new_rgb8(1200, 800);
        let mut png = Cursor::new(Vec::new());
        source.write_to(&mut png, ImageFormat::Png).unwrap();

        let prepared = encode(
            &crop(
                &decode(png.get_ref()).unwrap(),
                CropRect {
                    x: 0.1,
                    y: 0.0,
                    width: 0.5,
                    height: 0.75,
                },
            )
            .resize_exact(400, 400, FilterType::Triangle),
        )
        .unwrap();

        assert_eq!(prepared.mime, "image/jpeg");
        assert_eq!((prepared.width, prepared.height), (400, 400));
        assert_eq!(&prepared.bytes[..2], &[0xFF, 0xD8]); // JPEG magic number
    }
}
