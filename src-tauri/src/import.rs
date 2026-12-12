//! Refresh import: validates one extractor dump and saves it as a managed
//! snapshot in the dumps folder.
//!
//! Import runs in two phases. [`prepare`] reads the source read-only, waits
//! briefly to make sure the extractor is not still writing, and validates the
//! JSON under strict limits. [`apply`] then decides whether the snapshot is
//! unchanged, needs the user's confirmation, or can be written, and writes it
//! atomically as `<Character>.ini` with `_inventoryViewerImport` metadata.
//!
//! The module also provides the link-refusing file helpers ([`open_regular`],
//! [`regular`], [`directory`]) the rest of the crate uses for every untrusted
//! path.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Largest source dump accepted (20 MiB).
const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// Longest sanitized character filename stem, in bytes.
const MAX_NAME_BYTES: usize = 64;
/// Deepest JSON nesting accepted.
const MAX_DEPTH: usize = 64;
/// Longest JSON string or object key accepted (16 KiB).
const MAX_STRING_BYTES: usize = 16 * 1024;
/// Most entries in any single JSON array.
const MAX_ARRAY_LEN: usize = 100_000;
/// Most items across a character's inventory and stash combined.
const MAX_ITEMS: usize = 200_000;
/// Largest count, level, or weight accepted; matches the game's `i32` range.
const MAX_COUNT: u64 = i32::MAX as u64;
/// How long [`prepare`] waits after reading before re-checking the source,
/// to catch an extractor that is still writing.
const STABILITY_DELAY: Duration = Duration::from_millis(100);
/// Top-level key of the metadata added to saved snapshots. The historical
/// name is kept so existing snapshots stay recognized.
pub const IMPORT_METADATA: &str = "_inventoryViewerImport";

/// Returns the lowercase hexadecimal SHA-256 digest of `bytes`.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;

    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(&mut hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}

/// Result whose error is a user-facing message.
type Result<T> = std::result::Result<T, String>;

/// A validated source dump, ready for [`apply`].
pub struct Prepared {
    /// Character name exactly as written in the dump.
    pub name: String,
    /// Character level.
    pub level: u64,
    /// Path the dump was read from, recorded in the snapshot metadata.
    source: PathBuf,
    /// Size and modification time of the source when it was read.
    stamp: Value,
    /// SHA-256 of the source bytes.
    hash: String,
    /// Parsed dump document.
    value: Value,
    /// Whether both inventories are empty.
    empty: bool,
}

/// Returns whether `meta` describes a regular file that is not a link.
///
/// On Windows, any reparse point (`FILE_ATTRIBUTE_REPARSE_POINT`, `0x400`)
/// is rejected as well.
pub(crate) fn regular(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_file()
}

/// Opens `path` read-only without following links and checks the opened
/// handle is a regular file.
///
/// Uses `O_NOFOLLOW | O_NONBLOCK` on Unix (the latter so a FIFO cannot block
/// the open) and `FILE_FLAG_OPEN_REPARSE_POINT` on Windows.
///
/// # Errors
///
/// Returns a message when the open fails or the target is not a regular
/// file.
pub(crate) fn open_regular(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let file = options.open(path).map_err(|err| err.to_string())?;
    if !regular(&file.metadata().map_err(|err| err.to_string())?) {
        return Err("Expected a regular file without a symlink".into());
    }
    Ok(file)
}

/// Returns whether `meta` describes a real directory, not a link or reparse point.
pub(crate) fn directory(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_dir() && !meta.file_type().is_symlink()
}

/// Returns `{size, mtime}` for `meta`, with `mtime` as a nanosecond string
/// (or `null` when unavailable), used to detect file changes.
pub(crate) fn fingerprint(meta: &Metadata) -> Value {
    json!({
        "size": meta.len(),
        "mtime": meta.modified().ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|time| time.as_nanos().to_string()),
    })
}

/// Turns a character name into a filename stem that is valid on Windows
/// and Linux.
///
/// Removes control and reserved path characters, trims trailing dots and
/// spaces, and prefixes `_` to Windows device names such as `CON` or `COM1`.
///
/// # Errors
///
/// Returns a message when the result is empty or longer than 64 bytes.
pub fn sanitize(name: &str) -> Result<String> {
    let mut stem: String = name
        .chars()
        .filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c))
        .collect();
    stem = stem.trim_end_matches(['.', ' ']).to_owned();
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    let reserved = matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        device.strip_prefix(prefix).is_some_and(|tail| {
            matches!(
                tail,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if reserved {
        stem.insert(0, '_');
    }
    if stem.is_empty() || stem.len() > MAX_NAME_BYTES {
        return Err("Character filename must be 1–64 bytes after sanitization".into());
    }
    Ok(stem)
}

/// Strictly validates an extractor dump and returns
/// `(character_name, level, is_empty)`.
///
/// Requires the extractor's `modName`, a numeric version, exactly one
/// character whose `CharacterInfoData.name` matches its key, a level in
/// range, and well-typed item fields within [`MAX_COUNT`] and [`MAX_ITEMS`].
/// This is stricter than the lenient display parser in
/// [`crate::inventory::model`], because only valid dumps become snapshots.
///
/// # Errors
///
/// Returns a message naming the first violated rule.
pub(crate) fn validate(value: &Value) -> Result<(String, u64, bool)> {
    if value["modName"] != "Invent-O-Matic-Extractor" || !value["version"].is_number() {
        return Err("Expected an Invent-O-Matic-Extractor dump with a numeric version".into());
    }
    let records = value["characterInventories"]
        .as_object()
        .filter(|records| records.len() == 1)
        .ok_or("Expected exactly one character")?;
    let (name, record) = records.iter().next().unwrap();
    sanitize(name)?;
    let info = &record["CharacterInfoData"];
    if info["name"].as_str() != Some(name) {
        return Err("Character names do not match".into());
    }
    let level = info["level"]
        .as_u64()
        .filter(|n| (1..=MAX_COUNT).contains(n))
        .ok_or("Invalid character level")?;
    let mut count = 0;
    for field in ["playerInventory", "stashInventory"] {
        let items = record[field]
            .as_array()
            .ok_or_else(|| format!("Expected an array in {field}"))?;
        count += items.len();
        for item in items {
            if !item["text"].is_string()
                || item["filterFlag"]
                    .as_u64()
                    .is_none_or(|n| n > u64::from(u32::MAX))
            {
                return Err(format!("Invalid item name or filterFlag in {field}"));
            }
            for key in ["count", "itemLevel", "numLegendaryStars"] {
                if item
                    .get(key)
                    .is_some_and(|v| v.as_u64().is_none_or(|n| n > MAX_COUNT))
                {
                    return Err(format!("Invalid {key} in {field}"));
                }
            }
            if item.get("isLegendary").is_some_and(|v| !v.is_boolean())
                || item.get("ItemCardEntries").is_some_and(|v| !v.is_array())
                || item
                    .get("weight")
                    .is_some_and(|v| v.as_f64().is_none_or(|n| n < 0.0 || n > MAX_COUNT as f64))
            {
                return Err(format!("Invalid item fields in {field}"));
            }
        }
    }
    if count > MAX_ITEMS {
        return Err("Dump exceeds 200,000 items".into());
    }
    Ok((name.clone(), level, count == 0))
}

/// Parses JSON while enforcing [`MAX_DEPTH`], [`MAX_STRING_BYTES`], and
/// [`MAX_ARRAY_LEN`], and rejecting duplicate object keys, so a hostile dump
/// cannot exhaust memory or hide a second value behind a repeated key.
///
/// # Errors
///
/// Returns the JSON error, including which limit was exceeded.
pub(crate) fn parse(bytes: &[u8]) -> serde_json::Result<Value> {
    use serde::de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor};

    /// Deserialization seed that carries the current nesting depth.
    struct Json(usize);
    impl<'de> DeserializeSeed<'de> for Json {
        type Value = Value;
        fn deserialize<D: serde::Deserializer<'de>>(
            self,
            deserializer: D,
        ) -> std::result::Result<Value, D::Error> {
            if self.0 > MAX_DEPTH {
                return Err(D::Error::custom("JSON exceeds 64 levels of nesting"));
            }
            deserializer.deserialize_any(self)
        }
    }
    impl<'de> Visitor<'de> for Json {
        type Value = Value;
        fn expecting(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            output.write_str("a JSON value")
        }
        fn visit_bool<E: Error>(self, value: bool) -> std::result::Result<Value, E> {
            Ok(value.into())
        }
        fn visit_i64<E: Error>(self, value: i64) -> std::result::Result<Value, E> {
            Ok(value.into())
        }
        fn visit_u64<E: Error>(self, value: u64) -> std::result::Result<Value, E> {
            Ok(value.into())
        }
        fn visit_f64<E: Error>(self, value: f64) -> std::result::Result<Value, E> {
            Ok(value.into())
        }
        fn visit_unit<E: Error>(self) -> std::result::Result<Value, E> {
            Ok(Value::Null)
        }
        fn visit_str<E: Error>(self, value: &str) -> std::result::Result<Value, E> {
            if value.len() > MAX_STRING_BYTES {
                return Err(E::custom("JSON string exceeds 16 KiB"));
            }
            Ok(value.into())
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut sequence: A,
        ) -> std::result::Result<Value, A::Error> {
            let mut result = Vec::new();
            while let Some(value) = sequence.next_element_seed(Json(self.0 + 1))? {
                if result.len() == MAX_ARRAY_LEN {
                    return Err(A::Error::custom("JSON array exceeds 100,000 entries"));
                }
                result.push(value);
            }
            Ok(Value::Array(result))
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Value, A::Error> {
            let mut result = serde_json::Map::new();
            while let Some(key) = map.next_key::<String>()? {
                if key.len() > MAX_STRING_BYTES {
                    return Err(A::Error::custom("JSON key exceeds 16 KiB"));
                }
                if result.contains_key(&key) {
                    return Err(A::Error::custom("Duplicate JSON key"));
                }
                result.insert(key, map.next_value_seed(Json(self.0 + 1))?);
            }
            Ok(Value::Object(result))
        }
    }
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let value = Json(1).deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(value)
}

/// Reads and validates the dump at `path`; see [`prepare_with_stability_check`].
///
/// # Errors
///
/// Returns a message when the source is unsafe, too large, still changing,
/// or invalid.
pub fn prepare(path: &Path) -> Result<Prepared> {
    prepare_with_stability_check(path, || std::thread::sleep(STABILITY_DELAY))
}

/// Reads the dump at `path`, calls `wait`, and confirms the file did not
/// change before parsing and validating it.
///
/// The source must be a regular file of at most [`MAX_BYTES`], and its
/// fingerprint must match before opening, after opening, and after `wait`.
/// Tests inject `wait` to simulate a concurrent write.
///
/// # Errors
///
/// Returns a message when the source is unsafe, too large, changed while
/// being read, or is not a valid dump.
fn prepare_with_stability_check(path: &Path, wait: impl FnOnce()) -> Result<Prepared> {
    let before = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !regular(&before) {
        return Err("Source must be a regular file, without a symlink".into());
    }
    if before.len() > MAX_BYTES {
        return Err("Dump exceeds 20 MiB".into());
    }
    let file = open_regular(path)?;
    let stamp = fingerprint(&before);
    if fingerprint(&file.metadata().map_err(|e| e.to_string())?) != stamp {
        return Err("Dump changed while opening. Refresh again when extraction finishes".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    wait();
    let after = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !regular(&after) || fingerprint(&after) != stamp || bytes.len() as u64 != before.len() {
        return Err("Dump changed while reading. Refresh again when extraction finishes".into());
    }
    let value = parse(&bytes).map_err(|e| format!("Invalid dump JSON: {e}"))?;
    let (name, level, empty) = validate(&value)?;
    let hash = sha256_hex(&bytes);
    Ok(Prepared {
        name,
        level,
        source: path.to_owned(),
        stamp,
        hash,
        value,
        empty,
    })
}

/// Returns whether a snapshot in `records` was imported from `source` and
/// the source still has the fingerprint recorded then.
///
/// Restored snapshots never match, because their recorded source may belong
/// to another machine. A source without a modification time never matches.
pub fn source_is_unchanged(records: &[crate::inventory::LoadedDump], source: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(source) else {
        return false;
    };
    if !regular(&meta) || meta.len() > MAX_BYTES {
        return false;
    }
    let stamp = fingerprint(&meta);
    if stamp["mtime"].is_null() {
        return false;
    }
    records.iter().any(|record| {
        record.dump.import_metadata.as_ref().is_some_and(|saved| {
            saved["version"] == 1
                && saved["restored"] != true
                && saved["source"]
                    .as_str()
                    .is_some_and(|path| Path::new(path) == source)
                && saved["sourceFingerprint"] == stamp
        })
    })
}

/// Compares a prepared dump with the saved snapshot for the same character
/// without writing anything.
///
/// Returns `"new"` when there is no saved copy or the source is newer,
/// `"current"` when the contents match, `"old"` when the source is older,
/// and `"different"` when neither timestamp settles it. Among several saved
/// copies, an app-imported one wins, then the newest.
pub fn preview_status(
    dump: &Prepared,
    folder: Option<&Path>,
    records: &[crate::inventory::LoadedDump],
) -> &'static str {
    let name = dump.name.to_lowercase();
    let matched = records
        .iter()
        .filter(|record| {
            record
                .dump
                .character_inventories
                .keys()
                .any(|key| key.to_lowercase() == name)
        })
        .max_by_key(|record| {
            (
                record.dump.import_metadata.is_some(),
                record.modified,
                &record.file_name,
            )
        });
    let Some(record) = matched else { return "new" };
    let metadata = record.dump.import_metadata.as_ref().unwrap_or(&Value::Null);
    if metadata["hash"] == dump.hash
        || (metadata["hash"].is_null()
            && folder.is_some_and(|folder| {
                let Ok(file) = open_regular(&folder.join(&record.file_name)) else {
                    return false;
                };
                let mut bytes = Vec::new();
                file.take(MAX_BYTES + 1).read_to_end(&mut bytes).is_ok()
                    && bytes.len() as u64 <= MAX_BYTES
                    && parse(&bytes).is_ok_and(|value| value == dump.value)
            }))
    {
        return "current";
    }
    let nanos = |stamp: &Value| {
        stamp["mtime"]
            .as_str()
            .and_then(|value| value.parse::<u128>().ok())
    };
    let saved = nanos(&metadata["sourceFingerprint"]).or_else(|| {
        record
            .modified?
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|span| span.as_nanos())
    });
    match (nanos(&dump.stamp), saved) {
        (Some(source), Some(saved)) if source < saved => "old",
        (Some(source), Some(saved)) if source > saved => "new",
        _ => "different",
    }
}

/// Result of [`apply`].
pub enum Import {
    /// The saved snapshot already has these contents; nothing was written.
    Unchanged,
    /// Replacing the saved snapshot needs the user's approval.
    Confirm {
        /// Destination state to pass back to [`apply`] to perform the
        /// replacement; rejected if the destination has changed since.
        revision: String,
        /// User-facing description of the replacement.
        message: String,
    },
    /// The snapshot was written; holds a user-facing confirmation message.
    Saved(String),
}

/// Saves `dump` as `<sanitized name>.ini` in `folder`.
///
/// An existing file whose name matches case-insensitively is replaced in
/// place. A refresh from the same source with the same character name is
/// silent unless the incoming dump is empty; any other replacement returns
/// [`Import::Confirm`]. With `expected` set, the write proceeds only if the
/// destination still matches that revision. The record ID of a replaced
/// snapshot is kept; otherwise a new UUID is assigned. The final write is
/// atomic and fails if the destination changed during the import.
///
/// # Errors
///
/// Returns a message when the folder or destination is unsafe, the source
/// and destination are the same file, the destination holds several
/// characters or is not a character dump, the revision no longer matches,
/// or the write fails.
pub fn apply(folder: &Path, dump: &Prepared, expected: Option<&str>) -> Result<Import> {
    let folder_meta = fs::symlink_metadata(folder).map_err(|e| e.to_string())?;
    if !directory(&folder_meta) {
        return Err("Choose a regular destination folder".into());
    }
    let folder = folder.canonicalize().map_err(|e| e.to_string())?;
    let wanted = format!("{}.ini", sanitize(&dump.name)?);
    let mut target = folder.join(&wanted);
    let mut previous_target = None;
    for entry in fs::read_dir(&folder).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name().to_string_lossy().to_lowercase() == wanted.to_lowercase() {
            if previous_target.is_some() {
                return Err("Multiple existing filenames match the destination".into());
            }
            let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
            if !regular(&meta) {
                return Err("Destination must be a regular file, without a symlink".into());
            }
            target = entry.path();
            previous_target = Some(meta);
        }
    }
    if dump.source.canonicalize().map_err(|e| e.to_string())? == target {
        return Err("The source dump and saved dump must be different files".into());
    }
    let (records, _) =
        crate::inventory::read_dumps(&folder, &Default::default()).map_err(|e| e.to_string())?;
    let legacy = records.iter().find_map(|record| {
        record
            .dump
            .character_inventories
            .iter()
            .find(|(name, _)| name.to_lowercase() == dump.name.to_lowercase())
            .map(|(name, data)| (record, name, data.character_info.level))
    });
    let existing_bytes = if previous_target
        .as_ref()
        .is_some_and(|meta| meta.len() <= MAX_BYTES + 4096)
    {
        let mut bytes = Vec::new();
        open_regular(&target)?
            .take(MAX_BYTES + 4097)
            .read_to_end(&mut bytes)
            .map_err(|err| err.to_string())?;
        Some(bytes)
    } else {
        None
    };
    let existing: Value = existing_bytes
        .as_deref()
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .unwrap_or_default();
    if existing["characterInventories"]
        .as_object()
        .is_some_and(|records| records.len() > 1)
    {
        return Err("The destination file contains multiple characters. Choose another folder or move the file before importing".into());
    }
    if previous_target.is_some()
        && !existing["characterInventories"]
            .as_object()
            .and_then(|records| records.values().next())
            .is_some_and(|record| {
                record["playerInventory"].is_array() || record["stashInventory"].is_array()
            })
    {
        return Err("The destination file is not a character dump. Choose another folder or move the file before importing".into());
    }
    let metadata = &existing[IMPORT_METADATA];
    let name_matches = existing["characterInventories"]
        .as_object()
        .is_some_and(|records| records.len() == 1 && records.contains_key(&dump.name));
    if name_matches
        && (metadata["hash"] == dump.hash
            || existing_bytes
                .as_deref()
                .is_some_and(|bytes| sha256_hex(bytes) == dump.hash))
    {
        return Ok(Import::Unchanged);
    }
    let same_source =
        name_matches && metadata["version"] == 1 && metadata["source"] == json!(dump.source);
    let needs_confirmation =
        (previous_target.is_some() || legacy.is_some()) && (!same_source || dump.empty);
    let revision = format!(
        "{:?}:{:?}:{:?}",
        target,
        existing_bytes.as_ref().map(Sha256::digest),
        legacy.map(|(record, name, level)| (&record.file_name, record.modified, name, level))
    );
    if let Some(expected) = expected {
        if expected != revision {
            return Err("The destination changed. Refresh again before overwriting".into());
        }
    } else if needs_confirmation {
        let existing_name = legacy.map_or_else(
            || {
                target
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            },
            |(_, name, _)| name.to_string(),
        );
        let level = legacy
            .and_then(|(_, _, level)| level)
            .map_or_else(|| "unknown".into(), |n| n.to_string());
        let saved = legacy
            .and_then(|(record, _, _)| record.modified)
            .or_else(|| previous_target.as_ref()?.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        let date = saved.map_or_else(
            || "unknown import time".into(),
            |time| {
                let date = time::OffsetDateTime::from_unix_timestamp(time.as_secs() as i64);
                date.map_or_else(
                    |_| "unknown import time".into(),
                    |date| date.date().to_string(),
                )
            },
        );
        let contents = if dump.empty {
            "The incoming dump is empty. Overwriting removes the saved items."
        } else {
            "Overwriting replaces the saved inventory."
        };
        let message = format!(
            "Overwrite {existing_name} (Lv {level}, saved {date}) with {} (Lv {})? {contents}",
            dump.name, dump.level
        );
        return Ok(Import::Confirm { revision, message });
    }
    let mut output = dump.value.clone();
    output[IMPORT_METADATA] = json!({
        "version": 1,
        "id": crate::snapshots::record_id(metadata).unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        "hash": dump.hash,
        "source": dump.source,
        "sourceFingerprint": dump.stamp,
        "importedUnixMs": std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
    });
    let temp = crate::snapshots::stage_json(&folder, &output)?;
    let final_folder = fs::symlink_metadata(&folder).map_err(|err| err.to_string())?;
    if !directory(&final_folder) || folder.canonicalize().map_err(|err| err.to_string())? != folder
    {
        return Err("Destination folder changed during import".into());
    }
    match fs::symlink_metadata(&target) {
        Ok(meta)
            if regular(&meta)
                && previous_target
                    .as_ref()
                    .is_some_and(|previous| fingerprint(previous) == fingerprint(&meta)) =>
        {
            temp.persist(&target).map_err(|err| err.to_string())?;
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && previous_target.is_none() => {
            temp.persist_noclobber(&target)
                .map_err(|err| err.to_string())?;
        }
        _ => return Err("Destination changed during import. Refresh again".into()),
    }
    Ok(Import::Saved(format!(
        "Saved {}’s dump (Lv {})",
        dump.name, dump.level
    )))
}

/// Unit tests for source validation and snapshot import.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards that every bundled fixture validates and only the empty one is empty.
    #[test]
    fn fixtures_validate() {
        for n in 1..=5 {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../tests/fixtures/test{n}.json"));
            assert_eq!(prepare(&path).unwrap().empty, n == 5);
        }
    }

    /// Guards the unchanged skip and that a case-only rename needs confirmation.
    #[test]
    fn import_replaces_only_an_approved_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("saved");
        fs::create_dir(&folder).unwrap();
        let source = root.path().join("itemsmod.ini");
        let fixture = include_str!("../../tests/fixtures/test1.json").replace("\r\n", "\n");
        fs::write(&source, &fixture).unwrap();
        let dump = prepare(&source).unwrap();
        assert_eq!(
            dump.hash,
            "f487749d449754001a59b6a04b4ad7765b09bb699fd7ddf4ebffd06da30890a4"
        );
        assert!(matches!(
            apply(&folder, &dump, None).unwrap(),
            Import::Saved(_)
        ));
        assert!(matches!(
            apply(&folder, &dump, None).unwrap(),
            Import::Unchanged
        ));
        let saved = folder.join("Aster.ini");
        let original = fs::read(&saved).unwrap();
        assert!(original.ends_with(b"\r\n"));

        fs::write(&source, fixture.replace("Aster", "aster")).unwrap();
        let changed = prepare(&source).unwrap();
        let Import::Confirm { revision, .. } = apply(&folder, &changed, None).unwrap() else {
            panic!("case-only match needs confirmation");
        };
        assert_eq!(fs::read(&saved).unwrap(), original);
        assert!(matches!(
            apply(&folder, &changed, Some(&revision)).unwrap(),
            Import::Saved(_)
        ));
        assert!(!folder.join("aster.json").exists());
        let comparison = crate::inventory::load_folder(&folder, &Default::default()).unwrap();
        assert_eq!(comparison.characters.len(), 1);
        assert_eq!(comparison.characters[0].name, "aster");
    }

    /// Guards rejection of partial dumps, silent same-source updates, and that
    /// other characters' snapshots stay untouched.
    #[test]
    fn refresh_saves_complete_dumps_and_keeps_other_characters() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("saved");
        fs::create_dir(&folder).unwrap();
        let source = root.path().join("itemsmod.ini");
        let aster = include_str!("../../tests/fixtures/test1.json");
        let birch = include_str!("../../tests/fixtures/test2.json");

        fs::write(&source, &aster.as_bytes()[..aster.len() / 2]).unwrap();
        assert!(prepare(&source).is_err());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);

        fs::write(&source, aster).unwrap();
        let dump = prepare(&source).unwrap();
        assert!(matches!(
            apply(&folder, &dump, None).unwrap(),
            Import::Saved(_)
        ));
        let aster_path = folder.join("Aster.ini");
        let aster_saved = fs::read(&aster_path).unwrap();

        fs::write(&source, birch).unwrap();
        let dump = prepare(&source).unwrap();
        assert!(matches!(
            apply(&folder, &dump, None).unwrap(),
            Import::Saved(_)
        ));
        let other_path = folder.join("Birch.ini");
        let other_saved = fs::read(&other_path).unwrap();
        assert_eq!(fs::read(&aster_path).unwrap(), aster_saved);

        let updated = aster.replace("\"level\": 22", "\"level\": 499");
        assert_ne!(updated, aster);
        fs::write(&source, &updated).unwrap();
        let dump = prepare(&source).unwrap();
        assert_eq!(dump.level, 499);
        assert!(matches!(
            apply(&folder, &dump, None).unwrap(),
            Import::Saved(_)
        ));
        let updated_snapshot = fs::read(&aster_path).unwrap();
        assert_ne!(updated_snapshot, aster_saved);
        assert_eq!(fs::read(&other_path).unwrap(), other_saved);

        let different_source = root.path().join("manual.ini");
        fs::write(&different_source, aster).unwrap();
        let dump = prepare(&different_source).unwrap();
        assert!(matches!(
            apply(&folder, &dump, None).unwrap(),
            Import::Confirm { .. }
        ));
        assert_eq!(fs::read(&aster_path).unwrap(), updated_snapshot);
        assert_eq!(fs::read(&other_path).unwrap(), other_saved);
    }

    /// Guards detection of a source rewritten during the stability wait.
    #[test]
    fn changing_source_is_rejected_after_reading() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("itemsmod.ini");
        let fixture = include_bytes!("../../tests/fixtures/test1.json");
        fs::write(&source, fixture).unwrap();
        let error = prepare_with_stability_check(&source, || fs::write(&source, b"{").unwrap())
            .err()
            .unwrap();
        assert!(error.contains("Dump changed while reading"));
    }

    /// Guards refusal of linked sources, folders, and destination files.
    #[cfg(unix)]
    #[test]
    fn linked_sources_and_destinations_are_rejected() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("saved");
        fs::create_dir(&folder).unwrap();
        let source = root.path().join("real.ini");
        let bytes = include_bytes!("../../tests/fixtures/test1.json");
        fs::write(&source, bytes).unwrap();

        let link = root.path().join("source-link.ini");
        symlink(&source, &link).unwrap();
        assert!(prepare(&link).is_err());

        let dump = prepare(&source).unwrap();
        let folder_link = root.path().join("folder-link");
        symlink(&folder, &folder_link).unwrap();
        assert!(apply(&folder_link, &dump, None).is_err());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);

        symlink(&source, folder.join("Aster.ini")).unwrap();
        assert!(apply(&folder, &dump, None).is_err());
        assert_eq!(fs::read(&source).unwrap(), bytes);
    }

    /// Guards every preview status and that preview writes nothing.
    #[test]
    fn preview_distinguishes_new_current_and_older_dumps_without_writing() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("saved");
        fs::create_dir(&folder).unwrap();
        let source = root.path().join("itemsmod.ini");
        let fixture = include_str!("../../tests/fixtures/test1.json");
        let write_dump = |contents: &str, seconds| {
            fs::write(&source, contents).unwrap();
            File::options()
                .write(true)
                .open(&source)
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
            prepare_with_stability_check(&source, || {}).unwrap()
        };
        let first = write_dump(fixture, 1_800_000_000);
        assert_eq!(preview_status(&first, Some(&folder), &[]), "new");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        assert!(matches!(
            apply(&folder, &first, None).unwrap(),
            Import::Saved(_)
        ));
        let (records, _) = crate::inventory::read_dumps(&folder, &Default::default()).unwrap();
        assert!(source_is_unchanged(&records, &source));
        assert_eq!(preview_status(&first, Some(&folder), &records), "current");

        let changed = fixture.replace("\"level\": 22", "\"level\": 24");
        assert_ne!(fixture, changed);
        for (seconds, status) in [
            (1_799_999_999, "old"),
            (1_800_000_000, "different"),
            (1_800_000_001, "new"),
        ] {
            let next = write_dump(&changed, seconds);
            assert_eq!(preview_status(&next, Some(&folder), &records), status);
        }
        let saved = crate::inventory::load_folder(&folder, &Default::default()).unwrap();
        assert_eq!(saved.characters[0].level, Some(22));
    }

    /// Guards that an empty dump from the same source still needs confirmation.
    #[test]
    fn empty_dump_needs_approval_before_replacing_items() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("saved");
        fs::create_dir(&folder).unwrap();
        let source = root.path().join("itemsmod.ini");
        fs::write(&source, include_bytes!("../../tests/fixtures/test1.json")).unwrap();
        let dump = prepare(&source).unwrap();
        assert!(matches!(
            apply(&folder, &dump, None).unwrap(),
            Import::Saved(_)
        ));
        let target = folder.join("Aster.ini");
        let original = fs::read(&target).unwrap();

        let mut empty = dump.value.clone();
        let aster = &mut empty["characterInventories"]["Aster"];
        aster["playerInventory"] = json!([]);
        aster["stashInventory"] = json!([]);
        fs::write(&source, serde_json::to_vec(&empty).unwrap()).unwrap();
        let replacement = prepare(&source).unwrap();
        assert!(replacement.empty);
        let Import::Confirm { revision, .. } = apply(&folder, &replacement, None).unwrap() else {
            panic!("an empty replacement needs confirmation");
        };
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(matches!(
            apply(&folder, &replacement, Some(&revision)).unwrap(),
            Import::Saved(_)
        ));
        assert!(prepare(&target).unwrap().empty);
    }

    /// Guards that a non-dump file with the target name is never overwritten.
    #[test]
    fn import_preserves_non_dump_files() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("Aster.ini");
        let config = b"[Settings]\r\nenabled=1\r\n";
        fs::write(&target, config).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/test1.json");
        let dump = prepare(&source).unwrap();

        let error = apply(folder.path(), &dump, None).err().unwrap();
        assert!(error.contains("not a character dump"));
        assert_eq!(fs::read(target).unwrap(), config);
    }

    /// Guards rejection of duplicate keys, truncated JSON, and excess nesting.
    #[test]
    fn malformed_and_ambiguous_json_are_rejected() {
        assert!(parse(br#"{"level":1,"level":2}"#).is_err());
        assert!(parse(br#"{"level":"#).is_err());
        assert!(parse(&[b'['; MAX_DEPTH + 1]).is_err());
    }

    /// Guards the exact boundaries of the depth, string, and array limits.
    #[test]
    fn json_limits_accept_the_boundary_and_reject_one_over() {
        for (limit, make_json, error) in [
            (
                MAX_DEPTH,
                nested_json as fn(usize) -> String,
                "levels of nesting",
            ),
            (
                MAX_STRING_BYTES,
                |length| json!("a".repeat(length)).to_string(),
                "string exceeds",
            ),
            (
                MAX_ARRAY_LEN,
                |length| json!(vec![Value::Null; length]).to_string(),
                "array exceeds",
            ),
        ] {
            assert!(parse(make_json(limit).as_bytes()).is_ok());
            let failure = parse(make_json(limit + 1).as_bytes()).unwrap_err();
            assert!(failure.to_string().contains(error), "{failure}");
        }
    }

    /// Builds a JSON value nested exactly `depth` levels deep.
    fn nested_json(depth: usize) -> String {
        format!("{}null{}", "[".repeat(depth - 1), "]".repeat(depth - 1))
    }

    /// Guards that item counts must be integers within [`MAX_COUNT`].
    #[test]
    fn fixture_item_count_must_be_an_integer_in_range() {
        let mut value = parse(include_bytes!("../../tests/fixtures/test1.json")).unwrap();
        let items = &mut value["characterInventories"]["Aster"]["playerInventory"];
        items[0]["count"] = json!(MAX_COUNT);
        assert!(validate(&value).is_ok());
        for invalid in [json!(MAX_COUNT + 1), json!(-1), json!("2"), json!(1.5)] {
            value["characterInventories"]["Aster"]["playerInventory"][0]["count"] = invalid;
            assert_eq!(
                validate(&value).unwrap_err(),
                "Invalid count in playerInventory"
            );
        }
    }

    /// Guards that [`MAX_ITEMS`] counts inventory and stash together.
    #[test]
    fn total_item_limit_counts_both_inventories() {
        let mut value = parse(include_bytes!("../../tests/fixtures/test1.json")).unwrap();
        let record = &mut value["characterInventories"]["Aster"];
        let item = json!({ "text": "Synthetic item", "filterFlag": 1 });
        record["playerInventory"] = Value::Array(vec![item.clone(); MAX_ITEMS / 2]);
        record["stashInventory"] = Value::Array(vec![item.clone(); MAX_ITEMS - MAX_ITEMS / 2]);
        assert!(validate(&value).is_ok());
        value["characterInventories"]["Aster"]["stashInventory"]
            .as_array_mut()
            .unwrap()
            .push(item);
        assert_eq!(validate(&value).unwrap_err(), "Dump exceeds 200,000 items");
    }

    /// Guards the exact boundary of the source size limit.
    #[test]
    fn source_size_limit_accepts_a_valid_dump_at_the_boundary() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("itemsmod.ini");
        let mut fixture = include_bytes!("../../tests/fixtures/test1.json").to_vec();
        fixture.resize(MAX_BYTES as usize, b' ');
        fs::write(&source, &fixture).unwrap();
        assert!(prepare(&source).is_ok());

        let file = OpenOptions::new().write(true).open(&source).unwrap();
        file.set_len(MAX_BYTES + 1).unwrap();
        assert_eq!(prepare(&source).err().unwrap(), "Dump exceeds 20 MiB");
    }

    /// Guards device-name escaping, path stripping, and the filename length limit.
    #[test]
    fn filenames_are_portable() {
        assert_eq!(sanitize("CON.txt").unwrap(), "_CON.txt");
        assert_eq!(sanitize("../evil").unwrap(), "..evil");
        assert_eq!(sanitize("As\u{0007}ter").unwrap(), "Aster");
        assert!(sanitize("..").is_err());
        let name = "é".repeat(MAX_NAME_BYTES / 2);
        assert_eq!(sanitize(&name).unwrap(), name);
        assert!(sanitize(&format!("{name}a")).is_err());
    }
}
