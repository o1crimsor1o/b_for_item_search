//! User-selected reference images are normalized and kept in the app profile.
use std::fs;
use std::io::{BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageFormat, ImageReader, Limits};

use crate::inventory::types::ItemType;

type Result<T> = std::result::Result<T, String>;
const MAX_SOURCE_BYTES: u64 = 12 * 1024 * 1024;
const MAX_THUMBNAIL_BYTES: u64 = 1024 * 1024;
const THUMBNAIL_EDGE: u32 = 480;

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

fn image_directory_exists(path: &Path) -> Result<bool> {
    let directory = path.parent().ok_or("Invalid image destination.")?;
    match fs::symlink_metadata(directory) {
        Ok(meta) if crate::import::directory(&meta) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err("The item image folder must be a regular directory.".into()),
    }
}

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

fn data_url(bytes: &[u8]) -> Result<String> {
    if bytes.len() as u64 > MAX_THUMBNAIL_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("The saved item image is invalid. Choose the image again.".into());
    }
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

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
