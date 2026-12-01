//! Avatar image validation and canonicalisation.
//!
//! [`normalize`] is the only untrusted-input boundary: it sniffs the real image type from
//! magic bytes (never a client-supplied `Content-Type`), caps the upload size and decoded
//! pixel dimensions, and always re-encodes to a fixed 256x256 WebP -- which incidentally
//! strips EXIF metadata, embedded thumbnails, and any trailing bytes appended after a
//! format's end marker (a common polyglot trick), since none of that survives a decode +
//! re-encode round trip.
//!
//! [`AvatarStore`] persists the normalized bytes under a server-generated key (never
//! derived from user input), so path traversal is impossible: [`AvatarStore::read`] and
//! [`AvatarStore::delete`] both reject any key that doesn't match the key format they
//! themselves generate.

use std::io::Cursor;
use std::path::PathBuf;

use image::{imageops::FilterType, ImageFormat, ImageReader, Limits};
use uuid::Uuid;

/// Hard cap on an avatar upload's raw body size (2 MiB), checked before any decoding.
pub const MAX_UPLOAD_BYTES: usize = 2 * 1024 * 1024;
/// Hard cap on decoded width/height, checked from the header alone (before a full
/// decode), so an attacker can't force a huge allocation with a tiny file.
const MAX_DIMENSION: u32 = 4096;
/// Every stored avatar is re-encoded to exactly this size.
const OUTPUT_SIZE: u32 = 256;

/// Why an uploaded avatar was rejected. Never carries the (potentially attacker-crafted)
/// input bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AvatarError {
    #[error("file too large")]
    TooLarge,
    #[error("unsupported image type")]
    UnsupportedType,
    #[error("image dimensions too large")]
    TooManyPixels,
    #[error("corrupt image")]
    Corrupt,
}

fn decode_limits() -> Limits {
    let mut limits = Limits::no_limits();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits
}

/// Validates and canonicalises an uploaded avatar: magic-byte type sniffing (png/jpeg/webp
/// only), a 2 MiB body cap, a 4096x4096 decoded-dimension cap checked from the header
/// *before* a full decode, and finally a decode + resize-to-fill + re-encode to a
/// 256x256 lossless WebP. Run this inside `spawn_blocking`; it is pure CPU work.
pub fn normalize(bytes: &[u8]) -> Result<Vec<u8>, AvatarError> {
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(AvatarError::TooLarge);
    }

    let format = image::guess_format(bytes).map_err(|_| AvatarError::UnsupportedType)?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err(AvatarError::UnsupportedType);
    }

    // Read just the header to get dimensions, without decoding pixel data.
    let mut dimension_reader = ImageReader::with_format(Cursor::new(bytes), format);
    dimension_reader.limits(decode_limits());
    let (width, height) = match dimension_reader.into_dimensions() {
        Ok(dims) => dims,
        Err(image::ImageError::Limits(_)) => return Err(AvatarError::TooManyPixels),
        Err(_) => return Err(AvatarError::Corrupt),
    };
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(AvatarError::TooManyPixels);
    }

    // Full decode, with the same limits applied again as defense in depth.
    let mut decode_reader = ImageReader::with_format(Cursor::new(bytes), format);
    decode_reader.limits(decode_limits());
    let image = decode_reader.decode().map_err(|err| {
        if matches!(err, image::ImageError::Limits(_)) {
            AvatarError::TooManyPixels
        } else {
            AvatarError::Corrupt
        }
    })?;

    let resized = image.resize_to_fill(OUTPUT_SIZE, OUTPUT_SIZE, FilterType::Lanczos3);
    let rgba = resized.to_rgba8();

    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .encode(
            &rgba,
            OUTPUT_SIZE,
            OUTPUT_SIZE,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| AvatarError::Corrupt)?;

    Ok(out)
}

/// `true` if `key` matches the shape of a key [`AvatarStore::save`] generates
/// (`<uuidv7>.webp`): exactly 36 hex-digit-or-hyphen characters, a literal dot, then
/// `webp`. Used to reject any input that didn't come from `save` itself before it ever
/// touches the filesystem, making path traversal (`../..`, absolute paths, etc.)
/// impossible regardless of where the key originated.
fn is_valid_key(key: &str) -> bool {
    let Some(stem) = key.strip_suffix(".webp") else {
        return false;
    };
    stem.len() == 36 && stem.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Filesystem-backed avatar storage, keyed by a server-generated `<uuidv7>.webp` file
/// name under `dir`.
pub struct AvatarStore {
    dir: PathBuf,
}

impl AvatarStore {
    /// Opens (creating if missing) `dir` as the avatar storage root.
    pub fn new(dir: impl Into<PathBuf>) -> std::io::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    fn path_for(&self, key: &str) -> Option<PathBuf> {
        is_valid_key(key).then(|| self.dir.join(key))
    }

    /// Writes `bytes` (already [`normalize`]d) under a freshly generated key via a
    /// temp-file-then-rename, so a reader never observes a partially written file, and
    /// returns the key.
    pub fn save(&self, bytes: &[u8]) -> std::io::Result<String> {
        let key = format!("{}.webp", Uuid::now_v7());
        let final_path = self.dir.join(&key);
        let tmp_path = self.dir.join(format!("{key}.tmp"));
        std::fs::write(&tmp_path, bytes)?;
        if let Err(err) = std::fs::rename(&tmp_path, &final_path) {
            // Don't leave a stray `.tmp` file behind on a failed rename (e.g. a
            // cross-device `dir`, or a permissions error).
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(key)
    }

    /// Reads the file for `key`. Returns a `NotFound` io error for both a malformed key
    /// and a well-formed key with no file (callers map both to a 404).
    pub fn read(&self, key: &str) -> std::io::Result<Vec<u8>> {
        match self.path_for(key) {
            Some(path) => std::fs::read(path),
            None => Err(not_found()),
        }
    }

    /// Deletes the file for `key`, idempotently (already-missing is not an error).
    /// Silently no-ops for a malformed key rather than erroring, since callers only ever
    /// pass back a key this store itself generated.
    pub fn delete(&self, key: &str) -> std::io::Result<()> {
        let Some(path) = self.path_for(key) else {
            return Ok(());
        };
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
}

fn not_found() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::NotFound, "invalid avatar key")
}

/// Unused-in-non-test builds helper kept private to this module: lets tests inspect
/// the store's root directory without exposing `dir` itself publicly.
#[cfg(test)]
impl AvatarStore {
    fn dir_for_test(&self) -> &std::path::Path {
        &self.dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, RgbImage};

    fn tiny_rgb_image(size: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(size, size, |x, y| {
            image::Rgb([(x * 17) as u8, (y * 23) as u8, 128])
        }))
    }

    fn encode(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut out), format)
            .expect("encode should succeed");
        out
    }

    #[test]
    fn png_jpeg_webp_become_256_webp() {
        let image = tiny_rgb_image(8);
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            let bytes = encode(&image, format);
            let normalized = normalize(&bytes)
                .unwrap_or_else(|e| panic!("normalize should succeed for {format:?}: {e:?}"));

            assert_eq!(
                image::guess_format(&normalized).unwrap(),
                ImageFormat::WebP,
                "output should be webp for input {format:?}"
            );
            let out_image = image::load_from_memory(&normalized).unwrap();
            assert_eq!(out_image.width(), OUTPUT_SIZE);
            assert_eq!(out_image.height(), OUTPUT_SIZE);
        }
    }

    #[test]
    fn svg_html_and_exe_renamed_png_are_unsupported() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'></svg>".to_vec();
        let html = b"<!DOCTYPE html><html><body>hi</body></html>".to_vec();
        // A minimal PE header ("MZ...") -- the magic bytes of a Windows executable --
        // renamed/claimed as a PNG by whoever uploads it.
        let exe = b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00\xff\xff\x00\x00".to_vec();

        for bytes in [svg, html, exe] {
            assert_eq!(normalize(&bytes), Err(AvatarError::UnsupportedType));
        }
    }

    #[test]
    fn payload_after_png_iend_is_dropped_by_reencode() {
        let image = tiny_rgb_image(8);
        let mut bytes = encode(&image, ImageFormat::Png);
        bytes.extend_from_slice(b"TOTALLY-NOT-AN-IMAGE-PAYLOAD-APPENDED-AFTER-IEND");

        let normalized = normalize(&bytes).expect("trailing payload should still decode");
        let needle = b"TOTALLY-NOT-AN-IMAGE-PAYLOAD-APPENDED-AFTER-IEND";
        assert!(
            !normalized
                .windows(needle.len())
                .any(|w| w == needle.as_slice()),
            "re-encoded output must not contain the appended payload"
        );
    }

    #[test]
    fn huge_dimensions_tiny_file_is_too_many_pixels_without_decoding() {
        // Hand-crafted minimal PNG: valid 8-byte signature + IHDR claiming 60000x60000,
        // then a bogus (non-decodable) IDAT and a real IEND. `into_dimensions` must
        // report `TooManyPixels` from the IHDR alone, before any attempt to decode the
        // (fake, undersized) pixel data -- otherwise this would panic/OOM instead of
        // returning an error.
        fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
            let mut out = Vec::new();
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let mut crc_input = Vec::new();
            crc_input.extend_from_slice(kind);
            crc_input.extend_from_slice(data);
            out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
            out
        }

        // Minimal CRC-32 (IEEE 802.3), matching PNG's checksum. No crate dependency
        // needed for an 8-bit-at-a-time implementation.
        fn crc32(bytes: &[u8]) -> u32 {
            let mut crc: u32 = 0xffff_ffff;
            for &byte in bytes {
                crc ^= byte as u32;
                for _ in 0..8 {
                    if crc & 1 != 0 {
                        crc = (crc >> 1) ^ 0xedb8_8320;
                    } else {
                        crc >>= 1;
                    }
                }
            }
            !crc
        }

        let mut png = Vec::new();
        png.extend_from_slice(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n']);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&60_000u32.to_be_bytes()); // width
        ihdr.extend_from_slice(&60_000u32.to_be_bytes()); // height
        ihdr.push(8); // bit depth
        ihdr.push(2); // color type: truecolor
        ihdr.push(0); // compression
        ihdr.push(0); // filter
        ihdr.push(0); // interlace
        png.extend_from_slice(&chunk(b"IHDR", &ihdr));
        png.extend_from_slice(&chunk(b"IDAT", &[0u8; 4]));
        png.extend_from_slice(&chunk(b"IEND", &[]));

        assert_eq!(normalize(&png), Err(AvatarError::TooManyPixels));
    }

    #[test]
    fn truncated_image_is_corrupt() {
        let image = tiny_rgb_image(8);
        let bytes = encode(&image, ImageFormat::Png);
        let truncated = &bytes[..bytes.len() / 2];

        assert_eq!(normalize(truncated), Err(AvatarError::Corrupt));
    }

    #[test]
    fn over_2mib_is_too_large() {
        let mut bytes = encode(&tiny_rgb_image(8), ImageFormat::Png);
        bytes.resize(MAX_UPLOAD_BYTES + 1, 0);
        assert_eq!(normalize(&bytes), Err(AvatarError::TooLarge));
    }

    #[test]
    fn store_roundtrips_and_rejects_bad_keys() {
        let dir = std::env::temp_dir().join(format!("avatar-test-{}", Uuid::now_v7()));
        let store = AvatarStore::new(&dir).unwrap();
        assert!(store.dir_for_test().exists());

        let bytes = normalize(&encode(&tiny_rgb_image(8), ImageFormat::Png)).unwrap();
        let key = store.save(&bytes).unwrap();
        assert!(key.ends_with(".webp"));
        assert_eq!(store.read(&key).unwrap(), bytes);

        assert!(store.read("../../etc/passwd").is_err());
        assert!(store.read("not-a-valid-key.webp").is_err());

        store.delete(&key).unwrap();
        assert!(store.read(&key).is_err());
        // Idempotent: deleting again is not an error.
        store.delete(&key).unwrap();

        std::fs::remove_dir_all(&dir).ok();
    }
}
