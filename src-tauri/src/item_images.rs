//! User-selected reference images are normalized and kept in the app profile.
//!
//! The user picks a PNG or JPEG through the native dialog; it is decoded under
//! strict limits and stored as a PNG thumbnail of at most 480 pixels per edge
//! in `item-images/` under the app config directory. The webview receives
//! only `data:` URLs, never paths. Thumbnails are keyed by item type and
//! normalized name, so every roll of an item shares one image.

use std::fs;
use std::io::{BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageFormat, ImageReader, Limits};

use crate::inventory::types::ItemType;

/// Result whose error is a user-facing message.
type Result<T> = std::result::Result<T, String>;
/// Largest source image accepted (12 MiB).
const MAX_SOURCE_BYTES: u64 = 12 * 1024 * 1024;
/// Largest stored thumbnail read back (1 MiB).
const MAX_THUMBNAIL_BYTES: u64 = 1024 * 1024;
/// Longest thumbnail edge, in pixels.
const THUMBNAIL_EDGE: u32 = 480;

/// Returns the thumbnail path for an item: the SHA-256 of its type and
/// trimmed, lowercased name, under `item-images/`.
///
/// # Errors
///
/// Returns a message when the name is empty or over 16 KiB, or the config
/// directory is unknown.
pub fn path(item_type: ItemType, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() || name.len() > 16 * 1024 {
        return Err("Invalid item name.".into());
    }
    let key =
        crate::import::sha256_hex(format!("{item_type:?}\0{}", name.to_lowercase()).as_bytes());
    let config =
        crate::settings::config_dir().ok_or("Could not resolve the app config directory.")?;
    Ok(config.join("item-images").join(format!("{key}.png")))
}

/// Returns the stored thumbnail at `path` as a PNG `data:` URL, or `None`
/// when none is stored.
///
/// # Errors
///
/// Returns a message when the image folder or file is not regular, cannot
/// be read, or is not a valid stored thumbnail.
pub fn load(path: &Path) -> Result<Option<String>> {
    if !image_directory_exists(path)? {
        return Ok(None);
    }
    match fs::symlink_metadata(path) {
        Ok(_) => (),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.to_string()),
    }
    let mut bytes = Vec::new();
    crate::import::open_regular(path)?
        .take(MAX_THUMBNAIL_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    data_url(&bytes).map(Some)
}

/// Converts the image at `source` to a thumbnail, atomically stores it at
/// `destination`, and returns it as a `data:` URL. The source is only read.
///
/// # Errors
///
/// Returns a message when the source is not a regular PNG or JPEG of at most
/// 12 MiB, cannot be decoded within the limits, or the thumbnail cannot be
/// written.
pub fn save(source: &Path, destination: &Path) -> Result<String> {
    let source = crate::import::open_regular(source)?;
    if source.metadata().map_err(|err| err.to_string())?.len() > MAX_SOURCE_BYTES {
        return Err("Choose a PNG or JPEG image up to 12 MiB.".into());
    }
    let mut bytes = Vec::new();
    BufReader::new(source)
        .take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    let thumbnail = normalize(&bytes)?;
    let data = data_url(&thumbnail)?;

    let directory = destination.parent().ok_or("Invalid image destination.")?;
    fs::create_dir_all(directory).map_err(|err| err.to_string())?;
    let metadata = fs::symlink_metadata(directory).map_err(|err| err.to_string())?;
    if !crate::import::directory(&metadata) {
        return Err("The item image folder must be a regular directory.".into());
    }
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|err| err.to_string())?;
    file.write_all(&thumbnail).map_err(|err| err.to_string())?;
    file.persist(destination).map_err(|err| err.to_string())?;
    Ok(data)
}

/// Returns whether the folder containing `path` exists as a real directory.
///
/// # Errors
///
/// Returns a message when it exists but is a link or not a directory.
fn image_directory_exists(path: &Path) -> Result<bool> {
    let directory = path.parent().ok_or("Invalid image destination.")?;
    match fs::symlink_metadata(directory) {
        Ok(meta) if crate::import::directory(&meta) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err("The item image folder must be a regular directory.".into()),
    }
}

/// Deletes the thumbnail at `path`; a missing thumbnail is not an error.
///
/// # Errors
///
/// Returns a message when the image folder is not regular or deletion fails.
pub fn remove(path: &Path) -> Result<()> {
    if !image_directory_exists(path)? {
        return Ok(());
    }
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.to_string()),
    }
}

/// Decodes a PNG or JPEG and re-encodes it as a PNG thumbnail.
///
/// Decoding is limited to 8192 × 8192 pixels and 64 MiB of allocation so a
/// crafted image cannot exhaust memory.
///
/// # Errors
///
/// Returns a message for oversized input, other formats, or decode failures.
fn normalize(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err("Choose a PNG or JPEG image up to 12 MiB.".into());
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| err.to_string())?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err("Choose a valid PNG or JPEG image.".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|err| format!("Could not read image: {err}"))?;
    let mut output = Cursor::new(Vec::new());
    image
        .thumbnail(THUMBNAIL_EDGE, THUMBNAIL_EDGE)
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    Ok(output.into_inner())
}

/// Encodes PNG `bytes` as a `data:image/png;base64` URL.
///
/// # Errors
///
/// Returns a message when the bytes exceed [`MAX_THUMBNAIL_BYTES`] or lack
/// the PNG signature.
fn data_url(bytes: &[u8]) -> Result<String> {
    if bytes.len() as u64 > MAX_THUMBNAIL_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("The saved item image is invalid. Choose the image again.".into());
    }
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

/// Unit tests for thumbnail storage.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards resizing, the load/save/remove round trip, and rejection of non-raster input.
    #[test]
    fn selected_images_are_resized_and_round_trip_as_local_pngs() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("reference.png");
        image::RgbaImage::new(900, 600).save(&source).unwrap();
        let destination = directory.path().join("thumbnail.png");
        assert_eq!(load(&destination).unwrap(), None);
        let saved = save(&source, &destination).unwrap();
        assert!(saved.starts_with("data:image/png;base64,"));
        assert_eq!(load(&destination).unwrap(), Some(saved));
        assert_eq!(image::image_dimensions(&destination).unwrap(), (480, 320));
        remove(&destination).unwrap();
        assert_eq!(load(&destination).unwrap(), None);
        assert!(source.exists());
        assert!(normalize(b"<svg/>").is_err());
    }
}
