use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

pub const FILENAME: &str = "BetterInventoryConfig.json";
const MAX_BYTES: u64 = 256 * 1024;
const FIELDS: &[(&str, &str)] = &[
    ("debug", "Show mod debug output"),
    ("disableScrollWrap", "Disable scroll wrap"),
    ("disableShiftHotkeys", "Disable Shift hotkeys"),
    ("disableNumericalHotkeys", "Disable number hotkeys"),
    ("disableCategoryWeight", "Hide category weight"),
];

type Result<T> = std::result::Result<T, String>;

#[derive(Serialize)]
pub struct Field {
    key: &'static str,
    label: &'static str,
    value: bool,
    default: bool,
}

#[derive(Serialize)]
pub struct View {
    path: String,
    fields: Vec<Field>,
}

#[derive(Serialize)]
pub struct Preview {
    id: String,
    before: String,
    after: String,
}

pub struct Editor {
    path: PathBuf,
    original: String,
    value: Value,
    preview: Option<(String, String)>,
}

fn read(path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    crate::import::open_regular(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Better Inventory config exceeds 256 KiB".into());
    }
    String::from_utf8(bytes).map_err(|_| "Better Inventory config must be UTF-8".into())
}

fn resolve(path: &Path) -> Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.eq_ignore_ascii_case(FILENAME))
        .ok_or("Choose BetterInventoryConfig.json")?;
    let folder = path.parent().ok_or("The config has no parent folder")?;
    let canonical = folder.canonicalize().map_err(|error| error.to_string())?;
    let metadata = fs::symlink_metadata(&canonical).map_err(|error| error.to_string())?;
    if !crate::import::directory(&metadata) {
        return Err("The config must be inside a regular directory".into());
    }
    Ok(canonical.join(name))
}

impl Editor {
    pub fn load(path: &Path) -> Result<Self> {
        let path = resolve(path)?;
        let original = read(&path)?;
        let value = crate::import::parse(original.trim_start_matches('\u{feff}').as_bytes())
            .map_err(|error| format!("Invalid Better Inventory JSON: {error}"))?;
        let fields = value.as_object().ok_or("Expected a JSON object")?;
        for (key, _) in FIELDS {
            if fields.get(*key).is_some_and(|value| !value.is_boolean()) {
                return Err(format!("{key} must be true or false"));
            }
        }
        Ok(Self {
            path,
            original,
            value,
            preview: None,
        })
    }

    pub fn view(&self) -> View {
        View {
            path: self.path.display().to_string(),
            fields: FIELDS
                .iter()
                .map(|&(key, label)| Field {
                    key,
                    label,
                    value: self.value[key].as_bool().unwrap_or(false),
                    default: false,
                })
                .collect(),
        }
    }

    pub fn preview(&mut self, changes: BTreeMap<String, bool>) -> Result<Preview> {
        self.preview = None;
        if changes
            .keys()
            .any(|key| !FIELDS.iter().any(|(field, _)| field == key))
        {
            return Err("Unknown Better Inventory editor setting".into());
        }
        let mut value = self.value.clone();
        for (key, enabled) in changes {
            if value[&key].as_bool().unwrap_or(false) != enabled {
                value[key] = enabled.into();
            }
        }
        if value == self.value {
            return Err("No settings changed".into());
        }
        let after = serde_json::to_string_pretty(&value)
            .map_err(|error| error.to_string())?
            .replace('\n', "\r\n")
            + "\r\n";
        if after.len() as u64 > MAX_BYTES {
            return Err("The proposed file exceeds 256 KiB".into());
        }
        let id = Uuid::new_v4().to_string();
        self.preview = Some((id.clone(), after.clone()));
        Ok(Preview {
            id,
            before: self.original.clone(),
            after,
        })
    }

    pub fn apply(&mut self, id: &str) -> Result<View> {
        let (_, after) = self
            .preview
            .take()
            .filter(|(preview_id, _)| preview_id == id)
            .ok_or("Preview expired. Review the changes again")?;
        let value = serde_json::from_str(&after).map_err(|error| error.to_string())?;
        self.verify_current()?;
        let folder = self
            .path
            .parent()
            .ok_or("The config has no parent folder")?;
        let mut temporary =
            tempfile::NamedTempFile::new_in(folder).map_err(|error| error.to_string())?;
        temporary
            .write_all(after.as_bytes())
            .and_then(|()| temporary.as_file().sync_all())
            .map_err(|error| error.to_string())?;
        let name = self
            .path
            .file_name()
            .ok_or("The config has no filename")?
            .to_string_lossy();
        let now = time::OffsetDateTime::now_utc();
        let stamp = format!(
            "{}-{:02}{:02}{:02}",
            now.date(),
            now.hour(),
            now.minute(),
            now.second()
        );
        let backup_path = folder.join(format!("{name}.bak-{stamp}-{}", Uuid::new_v4()));
        let mut backup = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(backup_path)
            .map_err(|error| format!("Could not create backup: {error}"))?;
        backup
            .write_all(self.original.as_bytes())
            .and_then(|()| backup.sync_all())
            .map_err(|error| format!("Could not finish backup: {error}"))?;
        drop(backup);
        self.verify_current()?;
        temporary
            .persist(&self.path)
            .map_err(|error| format!("Could not replace config: {error}"))?;
        self.original = after;
        self.value = value;
        Ok(self.view())
    }

    fn verify_current(&self) -> Result<()> {
        if resolve(&self.path)? != self.path || read(&self.path)? != self.original {
            return Err("Config changed on disk. Reopen it before applying changes".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_requires_preview_and_preserves_unknown_fields() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILENAME);
        let original = "{\"debug\":true,\"future\":{\"value\":[1,2]}}\n";
        fs::write(&path, original).unwrap();
        let mut editor = Editor::load(&path).unwrap();
        assert!(editor.apply("missing").is_err());
        assert!(editor
            .preview(BTreeMap::from([("future".into(), true)]))
            .is_err());
        let preview = editor
            .preview(BTreeMap::from([("disableScrollWrap".into(), true)]))
            .unwrap();
        assert_eq!(preview.before, original);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        editor.apply(&preview.id).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert_eq!(saved, preview.after);
        assert!(!saved.replace("\r\n", "").contains('\n'));
        let saved: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(saved["future"]["value"][0], 1);
        assert_eq!(saved["debug"], true);
        assert_eq!(saved["disableScrollWrap"], true);
        let backup = fs::read_dir(folder.path())
            .unwrap()
            .filter_map(std::result::Result::ok)
            .find(|entry| entry.file_name().to_string_lossy().contains(".bak-"))
            .unwrap();
        assert_eq!(fs::read_to_string(backup.path()).unwrap(), original);
        assert!(editor.apply(&preview.id).is_err());
    }

    #[test]
    fn external_change_rejects_apply_without_touching_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILENAME);
        fs::write(&path, "{}").unwrap();
        let mut editor = Editor::load(&path).unwrap();
        let preview = editor
            .preview(BTreeMap::from([("disableShiftHotkeys".into(), true)]))
            .unwrap();
        let external = "{\"debug\":true}";
        fs::write(&path, external).unwrap();
        assert!(editor
            .apply(&preview.id)
            .err()
            .unwrap()
            .contains("changed on disk"));
        assert_eq!(fs::read_to_string(&path).unwrap(), external);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejects_invalid_values_and_non_config_names() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILENAME);
        fs::write(&path, r#"{"disableCategoryWeight":"false"}"#).unwrap();
        assert!(Editor::load(&path).is_err());
        let other = folder.path().join("other.json");
        fs::write(&other, "{}").unwrap();
        assert!(Editor::load(&other).is_err());
    }
}
