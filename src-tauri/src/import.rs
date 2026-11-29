use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const MAX_BYTES: u64 = 20 * 1024 * 1024;
const MAX_NAME_BYTES: usize = 64;
const MAX_DEPTH: usize = 64;
const MAX_STRING_BYTES: usize = 16 * 1024;
const MAX_ARRAY_LEN: usize = 100_000;
const MAX_ITEMS: usize = 200_000;
const MAX_COUNT: u64 = i32::MAX as u64;
const STABILITY_DELAY: Duration = Duration::from_millis(100);
pub const IMPORT_METADATA: &str = "_inventoryViewerImport";

fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;

    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(&mut hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}

type Result<T> = std::result::Result<T, String>;

pub struct Prepared {
    pub name: String,
    pub level: u64,
    source: PathBuf,
    stamp: Value,
    hash: String,
    value: Value,
    empty: bool,
}

fn regular(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_file()
}

fn open_regular(path: &Path) -> Result<File> {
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

fn fingerprint(meta: &Metadata) -> Value {
    json!({
        "size": meta.len(),
        "mtime": meta.modified().ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|time| time.as_nanos().to_string()),
    })
}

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

fn validate(value: &Value) -> Result<(String, u64, bool)> {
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

pub(crate) fn parse(bytes: &[u8]) -> serde_json::Result<Value> {
    use serde::de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor};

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

pub fn prepare(path: &Path) -> Result<Prepared> {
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
    std::thread::sleep(STABILITY_DELAY);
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
                && saved["source"]
                    .as_str()
                    .is_some_and(|path| Path::new(path) == source)
                && saved["sourceFingerprint"] == stamp
        })
    })
}

pub enum Import {
    Unchanged,
    Confirm { revision: String, message: String },
    Saved(String),
}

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
        "id": if metadata["id"].is_string() { metadata["id"].clone() } else { json!(uuid::Uuid::new_v4().to_string()) },
        "hash": dump.hash,
        "source": dump.source,
        "sourceFingerprint": dump.stamp,
        "importedUnixMs": std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
    });
    let mut temp = tempfile::NamedTempFile::new_in(&folder).map_err(|e| e.to_string())?;
    let serialized = serde_json::to_string(&output).map_err(|e| e.to_string())?;
    temp.write_all(serialized.replace('\n', "\r\n").as_bytes())
        .and_then(|()| temp.write_all(b"\r\n"))
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixtures_validate() {
        for n in 1..=5 {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../tests/fixtures/test{n}.json"));
            assert_eq!(prepare(&path).unwrap().empty, n == 5);
        }
    }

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

    #[test]
    fn malformed_and_ambiguous_json_are_rejected() {
        assert!(parse(br#"{"level":1,"level":2}"#).is_err());
        assert!(parse(br#"{"level":"#).is_err());
        assert!(parse(&[b'['; MAX_DEPTH + 1]).is_err());
    }

    #[test]
    fn filenames_are_portable() {
        assert_eq!(sanitize("CON.txt").unwrap(), "_CON.txt");
        assert_eq!(sanitize("../evil").unwrap(), "..evil");
        assert!(sanitize("..").is_err());
    }
}
