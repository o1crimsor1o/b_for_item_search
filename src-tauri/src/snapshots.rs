//! Management of app-imported snapshots. Manually copied dumps are read-only.
//!
//! A snapshot is a dump the app wrote into the dumps folder, carrying version
//! 1 import metadata with a record UUID. This module removes single
//! snapshots after re-verifying their identity, writes `.bfisbackup`
//! archives, and restores them into a fresh folder.
//!
//! A backup archive is a header line, one compact JSON snapshot per CRLF
//! record, and an end line, capped at 128 MiB in total. Restore stages every
//! record in a temporary folder and only publishes it by rename once all of
//! them validate.

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::import::{self, IMPORT_METADATA};
use crate::inventory::{self, Limits};

/// Result whose error is a user-facing message.
type Result<T> = std::result::Result<T, String>;
/// First line of every backup archive; also identifies the format version.
const BACKUP_HEADER: &[u8] = b"B for Item Search snapshot backup v1\r\n";
/// Final line of a complete backup archive.
const BACKUP_END: &[u8] = b"End of snapshots\r\n";
/// Largest backup archive written or read (128 MiB).
const MAX_BACKUP_BYTES: u64 = 128 * 1024 * 1024;

/// Returns the canonical UUID string from import metadata's `id`, if valid.
pub fn record_id(metadata: &Value) -> Option<String> {
    uuid::Uuid::parse_str(metadata["id"].as_str()?)
        .ok()
        .map(|id| id.to_string())
}

/// Writes `value` as one CRLF-terminated JSON record to a new temporary
/// file in `parent` and flushes it to disk, ready to be persisted atomically.
///
/// # Errors
///
/// Returns a message when the file cannot be created, written, or synced.
pub fn stage_json(parent: &Path, value: &Value) -> Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
    write_record(&mut file, value)?;
    file.as_file().sync_all().map_err(io_error)?;
    Ok(file)
}

/// Writes `value` as compact JSON followed by CRLF.
///
/// # Errors
///
/// Returns a message when serialization or the write fails.
fn write_record(file: &mut impl Write, value: &Value) -> Result<()> {
    serde_json::to_writer(&mut *file, value).map_err(io_error)?;
    file.write_all(b"\r\n").map_err(io_error)
}

/// Converts any displayable error into this module's message type.
fn io_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Returns the canonical path of `folder` after checking it is a real
/// directory rather than a link.
///
/// # Errors
///
/// Returns a message when the folder is missing, is a link, or cannot be
/// canonicalized.
fn checked_folder(folder: &Path) -> Result<PathBuf> {
    if !import::directory(&fs::symlink_metadata(folder).map_err(io_error)?) {
        return Err("Choose a regular folder without a symlink.".into());
    }
    folder.canonicalize().map_err(io_error)
}

/// Reads and validates the app-imported snapshot at `path`.
///
/// Returns `(document, record_id, character_name, fingerprint)`. The filename
/// must match the sanitized character name case-insensitively, because import
/// can keep the original case after an approved rename. The file's
/// fingerprint is checked again after reading so a concurrent change is
/// detected.
///
/// # Errors
///
/// Returns a message when the file cannot be opened safely, exceeds the
/// folder-scan size limit ([`Limits::max_file_bytes`]), is not a valid app-imported snapshot, has a mismatched name,
/// or changed while being read.
fn read_snapshot(path: &Path) -> Result<(Value, String, String, Value)> {
    let file = import::open_regular(path)?;
    let stamp = import::fingerprint(&file.metadata().map_err(io_error)?);
    let limit = Limits::default().max_file_bytes;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > limit {
        return Err("Snapshot exceeds the file size limit.".into());
    }
    let value = import::parse(&bytes).map_err(io_error)?;
    let (id, name) = identity(&value)?;
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_lowercase)
        != Some(format!("{}.ini", import::sanitize(&name)?.to_lowercase()))
    {
        return Err("The snapshot filename does not match its character.".into());
    }
    check_stamp(path, &stamp)?;
    Ok((value, id, name, stamp))
}

/// Returns the `(record_id, character_name)` of an app-imported snapshot.
///
/// # Errors
///
/// Returns a message when the import metadata is not version 1 with a valid
/// UUID, or the dump fails import validation.
fn identity(value: &Value) -> Result<(String, String)> {
    let metadata = &value[IMPORT_METADATA];
    let id = record_id(metadata)
        .filter(|_| metadata["version"] == 1)
        .ok_or("Expected an app-imported snapshot with a valid record ID.")?;
    let (name, _, _) = import::validate(value)?;
    Ok((id, name))
}

/// Confirms `path` is still a regular file with fingerprint `stamp`.
///
/// # Errors
///
/// Returns a "Snapshot changed" message when it is not.
fn check_stamp(path: &Path, stamp: &Value) -> Result<()> {
    let metadata = fs::symlink_metadata(path).map_err(io_error)?;
    if !import::regular(&metadata) || import::fingerprint(&metadata) != *stamp {
        return Err("Snapshot changed. Reload the folder and try again.".into());
    }
    Ok(())
}

/// Deletes the snapshot with record `id` from `folder`.
///
/// The snapshot must still have the import time the user saw
/// (`updated_unix_ms`), exactly one file must carry the ID, and neither any
/// of `protected_sources` nor the snapshot's own recorded source may resolve
/// to the file, so an extractor's output is never deleted.
///
/// # Errors
///
/// Returns a message when the folder is unusable, the snapshot is missing,
/// duplicated, changed, or protected, the file is no longer a valid
/// app-imported snapshot with a matching filename, or the deletion fails.
pub fn remove(
    folder: &Path,
    id: &str,
    updated_unix_ms: Option<u64>,
    protected_sources: &[PathBuf],
) -> Result<()> {
    let folder = checked_folder(folder)?;
    let (dumps, _) = inventory::read_dumps(&folder, &Limits::default()).map_err(io_error)?;
    let mut matches = dumps.iter().filter(|dump| {
        dump.dump
            .import_metadata
            .as_ref()
            .and_then(record_id)
            .as_deref()
            == Some(id)
    });
    let snapshot = matches.next().ok_or("Snapshot is no longer available.")?;
    if matches.next().is_some() {
        return Err("Multiple files use this snapshot ID. Reload and check the folder.".into());
    }
    let path = folder.join(&snapshot.file_name);
    let (value, current_id, _, stamp) = read_snapshot(&path)?;
    let metadata = &value[IMPORT_METADATA];
    if current_id != id || metadata["importedUnixMs"].as_u64() != updated_unix_ms {
        return Err("Snapshot changed. Reload the folder and confirm removal again.".into());
    }
    let recorded_source = metadata["source"].as_str().map(Path::new);
    if protected_sources
        .iter()
        .map(PathBuf::as_path)
        .chain(recorded_source)
        .any(|source| source.canonicalize().is_ok_and(|source| source == path))
    {
        return Err("This file is an extractor source. Choose a separate snapshot folder.".into());
    }
    check_stamp(&path, &stamp)?;
    fs::remove_file(path).map_err(io_error)
}

/// Writes every app-imported snapshot in `folder` to a new archive at
/// `destination` and returns how many were saved.
///
/// Refuses to write a partial backup: any file the folder scan skipped
/// aborts the backup. The archive is written to a temporary file and
/// persisted without overwriting an existing file.
///
/// # Errors
///
/// Returns a message when the folder is unusable, a file was skipped, a
/// snapshot is invalid or duplicated, the archive would exceed 128 MiB,
/// there is nothing to back up, or `destination` already exists.
pub fn backup(folder: &Path, destination: &Path) -> Result<usize> {
    let folder = checked_folder(folder)?;
    let limits = Limits::default();
    let (dumps, skipped) = inventory::read_dumps(&folder, &limits).map_err(io_error)?;
    if !skipped.is_empty() {
        return Err(format!(
            "The backup would leave files out, so none was made: {}",
            skipped.join("; ")
        ));
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
    file.write_all(BACKUP_HEADER).map_err(io_error)?;
    let mut ids = HashSet::new();
    let mut filenames = HashSet::new();
    for dump in dumps {
        if !dump
            .dump
            .import_metadata
            .as_ref()
            .is_some_and(|meta| meta["version"] == 1)
        {
            continue;
        }
        let (value, id, name, _) = read_snapshot(&folder.join(dump.file_name))?;
        if !ids.insert(id) || !filenames.insert(import::sanitize(&name)?.to_lowercase()) {
            return Err("Multiple snapshots use the same record ID or character filename.".into());
        }
        write_record(&mut file, &value)?;
        if file.as_file().metadata().map_err(io_error)?.len() + BACKUP_END.len() as u64
            > MAX_BACKUP_BYTES
        {
            return Err("Backup exceeds 128 MiB.".into());
        }
    }
    if ids.is_empty() {
        return Err("There are no imported snapshots to back up.".into());
    }
    file.write_all(BACKUP_END).map_err(io_error)?;
    file.as_file().sync_all().map_err(io_error)?;
    file.persist_noclobber(destination).map_err(|err| {
        format!(
            "Could not create backup. Choose a new filename. ({})",
            err.error
        )
    })?;
    Ok(ids.len())
}

/// Restores the archive at `backup` into a new `Restored snapshots <uuid>`
/// folder under `parent` and returns its path.
///
/// Each restored snapshot is marked `restored` so its source path and
/// fingerprint, which may come from another machine, never cause a refresh
/// to be skipped. Nothing is published unless every record validates.
///
/// # Errors
///
/// Returns a message when `parent` is unusable, the archive cannot be opened
/// as a regular file, is not a backup, is truncated, exceeds the size or
/// file-count limits, holds no snapshots, or holds invalid or duplicate
/// records.
pub fn restore(backup: &Path, parent: &Path) -> Result<PathBuf> {
    let parent = checked_folder(parent)?;
    let file = import::open_regular(backup)?;
    if file.metadata().map_err(io_error)?.len() > MAX_BACKUP_BYTES {
        return Err("Backup exceeds 128 MiB.".into());
    }
    let mut reader = BufReader::new(file.take(MAX_BACKUP_BYTES + 1));
    let mut header = [0; BACKUP_HEADER.len()];
    if reader.read_exact(&mut header).is_err() || header != BACKUP_HEADER {
        return Err("Choose a B for Brahmin Item Search snapshot backup.".into());
    }
    let staged = tempfile::tempdir_in(&parent).map_err(io_error)?;
    let limits = Limits::default();
    let mut line = Vec::new();
    let mut ids = HashSet::new();
    let mut filenames = HashSet::new();
    loop {
        line.clear();
        let read = (&mut reader)
            .take(limits.max_file_bytes + 1)
            .read_until(b'\n', &mut line)
            .map_err(io_error)?;
        if line == BACKUP_END && reader.fill_buf().map_err(io_error)?.is_empty() {
            break;
        }
        if read == 0
            || read as u64 > limits.max_file_bytes
            || !line.ends_with(b"\r\n")
            || ids.len() >= limits.max_files
            || reader.get_ref().limit() == 0
        {
            return Err("Backup is incomplete or exceeds the restore limits.".into());
        }
        let mut value = import::parse(&line).map_err(io_error)?;
        let (id, name) = identity(&value)?;
        let stem = import::sanitize(&name)?;
        if !ids.insert(id) || !filenames.insert(stem.to_lowercase()) {
            return Err("Backup contains duplicate records.".into());
        }
        // A source path and fingerprint from another machine must not skip a refresh.
        if let Some(metadata) = value[IMPORT_METADATA].as_object_mut() {
            metadata.insert("restored".into(), Value::Bool(true));
        }
        stage_json(staged.path(), &value)?
            .persist_noclobber(staged.path().join(format!("{stem}.ini")))
            .map_err(io_error)?;
    }
    if ids.is_empty() {
        return Err("The backup contains no snapshots.".into());
    }
    let destination = parent.join(format!("Restored snapshots {}", uuid::Uuid::new_v4()));
    fs::rename(staged.path(), &destination).map_err(io_error)?;
    Ok(destination)
}

/// Unit tests for snapshot removal, backup, and restore.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards the round trip of IDs and timestamps, refusal of partial or
    /// existing backups, removal protection, and rejection of truncated archives.
    #[test]
    fn backup_and_restore_keep_ids_and_removal_only_touches_the_selected_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("saved");
        fs::create_dir(&folder).unwrap();

        let source = root.path().join("source.ini");
        let aster = include_bytes!("../../tests/fixtures/test1.json");
        let birch = include_bytes!("../../tests/fixtures/test2.json");
        for bytes in [aster.as_slice(), birch.as_slice()] {
            fs::write(&source, bytes).unwrap();
            let dump = import::prepare(&source).unwrap();
            assert!(matches!(
                import::apply(&folder, &dump, None).unwrap(),
                import::Import::Saved(_)
            ));
        }
        let manual = folder.join("manual copy.json");
        fs::write(&manual, aster).unwrap();
        let existing = inventory::load_folder(&folder, &Limits::default()).unwrap();
        let character = &existing.characters[0];
        let id = character.record_id.as_deref().unwrap();

        let archive = root.path().join("inventory.bfisbackup");
        assert_eq!(backup(&folder, &archive).unwrap(), 2);
        assert!(backup(&folder, &archive).is_err());
        let restored = restore(&archive, root.path()).unwrap();
        let result = inventory::load_folder(&restored, &Limits::default()).unwrap();
        assert_eq!(
            result
                .characters
                .iter()
                .map(|c| (&c.name, &c.record_id, c.updated_unix_ms))
                .collect::<Vec<_>>(),
            existing
                .characters
                .iter()
                .map(|c| (&c.name, &c.record_id, c.updated_unix_ms))
                .collect::<Vec<_>>()
        );
        assert_eq!(result.items.len(), existing.items.len());
        fs::write(folder.join("broken.ini"), b"not a snapshot").unwrap();
        let incomplete = root.path().join("incomplete.bfisbackup");
        assert!(backup(&folder, &incomplete)
            .unwrap_err()
            .contains("broken.ini"));
        assert!(!incomplete.exists());
        fs::remove_file(folder.join("broken.ini")).unwrap();
        assert!(fs::read(restored.join("Aster.ini"))
            .unwrap()
            .ends_with(b"\r\n"));
        let (records, _) = inventory::read_dumps(&restored, &Limits::default()).unwrap();
        assert!(!import::source_is_unchanged(&records, &source));

        let snapshot = folder.join("Aster.ini");
        assert!(remove(
            &folder,
            id,
            character.updated_unix_ms,
            std::slice::from_ref(&snapshot)
        )
        .is_err());
        assert!(remove(&folder, id, Some(1), &[]).is_err());
        let untouched = fs::read(folder.join("Birch.ini")).unwrap();
        remove(
            &folder,
            id,
            character.updated_unix_ms,
            std::slice::from_ref(&source),
        )
        .unwrap();
        assert!(!snapshot.exists());
        assert_eq!(fs::read(&manual).unwrap(), aster);
        assert_eq!(fs::read(&source).unwrap(), birch);
        assert_eq!(fs::read(folder.join("Birch.ini")).unwrap(), untouched);

        let truncated = root.path().join("truncated.bfisbackup");
        let data = fs::read(&archive).unwrap();
        fs::write(&truncated, &data[..data.len() - BACKUP_END.len()]).unwrap();
        let before = fs::read_dir(root.path()).unwrap().count();
        assert!(restore(&truncated, root.path()).is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), before);
    }
}
