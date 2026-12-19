//! JS: skill/scripts/lib/png.mjs
//!
//! PNG decode/encode plus `loadRaster`. The JS hand-rolled a decoder/encoder
//! and shelled out to dwebp/sips/magick/convert for non-PNG formats; here the
//! `png` crate owns the codec and the `image` crate owns WebP/JPEG/GIF decode,
//! so nothing spawns a subprocess.
//!
//! `decode_png` yields RGBA8 identical to the JS decoder: every color type is
//! reduced to 8-bit RGBA (16-bit -> high byte, palette expanded, grayscale
//! broadcast to r=g=b, tRNS applied). Encoder byte-for-byte parity with JS
//! zlib is NOT a goal (a different deflate); the invariant is that decode after
//! encode round-trips the pixels, which the tests assert.

use crate::raster::Image;
use std::collections::HashMap;
use std::io::Cursor;

pub const SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/// JS: isPng(buf).
pub fn is_png(buf: &[u8]) -> bool {
    buf.len() > 8 && buf[..8] == SIGNATURE
}

/// A decoded raster plus any tEXt key/value pairs (JS: decodePng().text).
pub struct Decoded {
    pub image: Image,
    pub text: HashMap<String, String>,
}

/// JS: decodePng(buf) -> RGBA8.
pub fn decode_png(buf: &[u8]) -> Result<Decoded, String> {
    if !is_png(buf) {
        return Err("png: not a PNG (bad signature)".into());
    }
    let mut dec = png::Decoder::new(Cursor::new(buf));
    // EXPAND: palette -> RGB, sub-8-bit gray -> 8-bit, tRNS -> alpha.
    // STRIP_16: 16-bit -> 8-bit by keeping the high byte (JS reads line[i*2]).
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| format!("png: {e}"))?;
    let bufsize = reader.output_buffer_size().ok_or("png: image too large")?;
    let mut raw = vec![0u8; bufsize];
    let info = reader.next_frame(&mut raw).map_err(|e| format!("png: {e}"))?;
    let (w, h) = (info.width as usize, info.height as usize);
    raw.truncate(info.buffer_size());
    let data = to_rgba8(&raw, w, h, info.color_type);

    let mut text = HashMap::new();
    for c in &reader.info().uncompressed_latin1_text {
        text.entry(c.keyword.clone()).or_insert_with(|| c.text.clone());
    }
    Ok(Decoded { image: Image { width: w, height: h, data }, text })
}

fn to_rgba8(raw: &[u8], w: usize, h: usize, ct: png::ColorType) -> Vec<u8> {
    let n = w * h;
    let mut out = vec![0u8; n * 4];
    match ct {
        png::ColorType::Rgba => out.copy_from_slice(&raw[..n * 4]),
        png::ColorType::Rgb => {
            for i in 0..n {
                out[i * 4] = raw[i * 3];
                out[i * 4 + 1] = raw[i * 3 + 1];
                out[i * 4 + 2] = raw[i * 3 + 2];
                out[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for i in 0..n {
                let v = raw[i * 2];
                out[i * 4] = v;
                out[i * 4 + 1] = v;
                out[i * 4 + 2] = v;
                out[i * 4 + 3] = raw[i * 2 + 1];
            }
        }
        png::ColorType::Grayscale => {
            for i in 0..n {
                let v = raw[i];
                out[i * 4] = v;
                out[i * 4 + 1] = v;
                out[i * 4 + 2] = v;
                out[i * 4 + 3] = 255;
            }
        }
        png::ColorType::Indexed => {
            // EXPAND removes Indexed; kept for completeness.
            for i in 0..n {
                let v = raw[i];
                out[i * 4] = v;
                out[i * 4 + 1] = v;
                out[i * 4 + 2] = v;
                out[i * 4 + 3] = 255;
            }
        }
    }
    out
}

/// JS: encodePng({width,height,data}, {text, level}). 8-bit RGBA out.
pub fn encode_png(img: &Image, text: &[(String, String)]) -> Result<Vec<u8>, String> {
    if img.data.len() != img.width * img.height * 4 {
        return Err(format!(
            "png: data length {} != {}x{}x4",
            img.data.len(),
            img.width,
            img.height
        ));
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width as u32, img.height as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        for (k, v) in text {
            let _ = enc.add_text_chunk(k.clone(), v.clone());
        }
        let mut writer = enc.write_header().map_err(|e| format!("png: {e}"))?;
        writer.write_image_data(&img.data).map_err(|e| format!("png: {e}"))?;
    }
    Ok(out)
}

/// Encode an RGBA8 image as baseline RGB JPEG at the given quality (1..=100).
/// Transparent pixels are composited onto white paper so screenshots never turn black.
pub fn encode_jpeg(img: &Image, quality: u8) -> Result<Vec<u8>, String> {
    if img.data.len() != img.width * img.height * 4 {
        return Err(format!(
            "jpeg: data length {} != {}x{}x4",
            img.data.len(),
            img.width,
            img.height
        ));
    }
    let n = img.width * img.height;
    let mut rgb = vec![0u8; n * 3];
    for i in 0..n {
        let a = img.data[i * 4 + 3] as u32;
        if a == 255 {
            rgb[i * 3] = img.data[i * 4];
            rgb[i * 3 + 1] = img.data[i * 4 + 1];
            rgb[i * 3 + 2] = img.data[i * 4 + 2];
        } else {
            let inv = 255 - a;
            rgb[i * 3] = ((img.data[i * 4] as u32 * a + 255 * inv) / 255) as u8;
            rgb[i * 3 + 1] = ((img.data[i * 4 + 1] as u32 * a + 255 * inv) / 255) as u8;
            rgb[i * 3 + 2] = ((img.data[i * 4 + 2] as u32 * a + 255 * inv) / 255) as u8;
        }
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100))
        .encode(
            &rgb,
            img.width as u32,
            img.height as u32,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("jpeg: {e}"))?;
    Ok(out)
}

/// JS: loadRaster(file). PNG natively; WebP/JPEG/GIF through the `image` crate
/// (replacing the JS dwebp/sips/magick/convert shell-outs). Non-PNG sources are
/// decoded from their own bytes on every call so an edited source can never be
/// shadowed by an older conversion. AVIF is deferred to step 2.
pub fn load_raster(file: &std::path::Path) -> Result<(Decoded, std::path::PathBuf), String> {
    let buf = std::fs::read(file).map_err(|e| format!("png: {file:?}: {e}"))?;
    if is_png(&buf) {
        return Ok((decode_png(&buf)?, file.to_path_buf()));
    }
    let image = decode_source(&buf)
        .map_err(|e| format!("png: {file:?} is not a PNG and could not be decoded: {e}"))?;
    Ok((Decoded { image, text: HashMap::new() }, file.to_path_buf()))
}

/// Decode an image from its own bytes, using any format `load_raster` reads.
pub fn decode_source(bytes: &[u8]) -> Result<Image, String> {
    if is_png(bytes) {
        return Ok(decode_png(bytes)?.image);
    }
    let rgba = image::load_from_memory(bytes).map_err(|e| format!("not a decodable image: {e}"))?.to_rgba8();
    let (width, height) = (rgba.width() as usize, rgba.height() as usize);
    Ok(Image { width, height, data: rgba.into_raw() })
}

/// Decode a static review image from its pinned bytes. Keep the original file
/// as review evidence.
pub fn decode_review_image(bytes: &[u8]) -> Result<(Image, &'static str), String> {
    if is_png(bytes) {
        if bytes.len() < 24 { return Err("truncated PNG".into()); }
        let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        if u64::from(width) * u64::from(height) > 32_000_000 { return Err("preview exceeds 32 megapixels".into()); }
        return Ok((decode_png(bytes)?.image, "PNG"));
    }
    let format = image::guess_format(bytes).map_err(|e| format!("unsupported review image: {e}"))?;
    let name = match format {
        image::ImageFormat::WebP => {
            let decoder = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
            if decoder.has_animation() { return Err("animated WebP requires a static review state".into()); }
            "WebP"
        },
        image::ImageFormat::Jpeg => "JPEG",
        _ => return Err("review images must be static PNG, WebP or JPEG".into()),
    };
    let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if u64::from(width) * u64::from(height) > 32_000_000 { return Err("preview exceeds 32 megapixels".into()); }
    let rgba = image::load_from_memory_with_format(bytes, format).map_err(|e| e.to_string())?.to_rgba8();
    Ok((Image {width: width as usize, height: height as usize, data: rgba.into_raw()}, name))
}

#[cfg(test)]
mod review_image_tests {
    use super::*;

    fn lossless_webp(pixel: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
            .encode(&pixel, 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        bytes
    }

    #[test]
    fn review_webp_and_jpeg_decode_original_bytes_and_keep_alpha() {
        let pixels = [25, 90, 65, 120, 200, 40, 35, 255];
        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp).encode(&pixels, 2, 1, image::ExtendedColorType::Rgba8).unwrap();
        let (decoded, format) = decode_review_image(&webp).unwrap();
        assert_eq!(format, "WebP"); assert_eq!(decoded.width, 2); assert_eq!(decoded.data, pixels);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode(&[25, 90, 65], 1, 1, image::ExtendedColorType::Rgb8).unwrap();
        let (decoded, format) = decode_review_image(&jpeg).unwrap();
        assert_eq!(format, "JPEG"); assert_eq!(decoded.data[3], 255);
        assert!(decode_review_image(b"not an image").is_err());
    }

    #[test]
    fn load_raster_reads_an_edited_non_png_source() {
        let unique = format!(
            "impeccable-load-raster-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("comp.webp");

        std::fs::write(&source, lossless_webp([20, 40, 60, 255])).unwrap();
        let first = load_raster(&source).unwrap().0.image;
        let mut cache_name = source.as_os_str().to_os_string();
        cache_name.push(".png");
        std::fs::write(
            std::path::PathBuf::from(cache_name),
            encode_png(&first, &[]).unwrap(),
        )
        .unwrap();
        std::fs::write(&source, lossless_webp([200, 180, 160, 255])).unwrap();
        let second = load_raster(&source).unwrap().0.image;

        assert_eq!(first.data, [20, 40, 60, 255]);
        assert_eq!(second.data, [200, 180, 160, 255]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn encode_jpeg_round_trips_dimensions_and_composites_alpha_on_white() {
        let img = Image {
            width: 2,
            height: 1,
            data: vec![0, 0, 0, 0, 40, 80, 120, 255],
        };
        let bytes = encode_jpeg(&img, 90).unwrap();
        let (decoded, format) = decode_review_image(&bytes).unwrap();
        assert_eq!(format, "JPEG");
        assert_eq!((decoded.width, decoded.height), (2, 1));
        assert!(decoded.data[0] > 235 && decoded.data[1] > 235 && decoded.data[2] > 235);
    }
}
