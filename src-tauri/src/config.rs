mod jsonc;
mod workbench;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

const MAX_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mod {
    BetterInventory,
    ImprovedPipboyStats,
    ImprovedWorkbench,
}

impl Mod {
    pub fn filename(self) -> &'static str {
        match self {
            Self::BetterInventory => "BetterInventoryConfig.json",
            Self::ImprovedPipboyStats => "ImprovedPipboyStatsConfig.json",
            Self::ImprovedWorkbench => "ImprovedWorkbenchConfig.json",
        }
    }

    fn comments(self) -> bool {
        !matches!(self, Self::BetterInventory)
    }

    fn fields(self) -> &'static [Definition] {
        match self {
            Self::BetterInventory => &[
                ("debug", "Show mod debug output", Kind::Toggle(false)),
                (
                    "disableScrollWrap",
                    "Disable scroll wrap",
                    Kind::Toggle(false),
                ),
                (
                    "disableShiftHotkeys",
                    "Disable Shift hotkeys",
                    Kind::Toggle(false),
                ),
                (
                    "disableNumericalHotkeys",
                    "Disable number hotkeys",
                    Kind::Toggle(false),
                ),
                (
                    "disableCategoryWeight",
                    "Hide category weight",
                    Kind::Toggle(false),
                ),
            ],
            Self::ImprovedWorkbench => workbench::FIELDS,
            Self::ImprovedPipboyStats => &[
                (
                    "EnableHotkeyTabChanges",
                    "Enable number-key tab changes",
                    Kind::Toggle(true),
                ),
                (
                    "CurrentlyText",
                    "Current effects heading",
                    Kind::Text("\nCurrently:"),
                ),
                (
                    "HideOtherFromEffectsTab",
                    "Hide effects matching these names",
                    Kind::List,
                ),
                ("HidePerks", "Hide perks matching these names", Kind::List),
                ("MapPerkNames", "Effect-to-perk names", Kind::Map(false)),
                ("CurveDataHeaders", "Curve table headings", Kind::Map(false)),
                ("CurveDataDirectories", "Curve table paths", Kind::Map(true)),
            ],
        }
    }
}

type Definition = (&'static str, &'static str, Kind);

#[derive(Clone, Copy)]
enum Kind {
    Toggle(bool),
    Text(&'static str),
    List,
    Map(bool),
    Integer(i64, i64, i64),
    Number(f64, f64, f64),
    Alignment(&'static str),
    Color(&'static str),
    QuantityMap,
    OptionalList,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Toggle(_) => "toggle",
            Self::Text(_) => "text",
            Self::List | Self::OptionalList => "list",
            Self::Integer(..) => "integer",
            Self::Number(..) => "number",
            Self::Alignment(_) => "alignment",
            Self::Color(_) => "color",
            Self::QuantityMap => "quantityMap",
            Self::Map(false) => "textMap",
            Self::Map(true) => "listMap",
        }
    }

    fn default(self) -> Value {
        match self {
            Self::Toggle(value) => value.into(),
            Self::Text(value) => value.into(),
            Self::List | Self::OptionalList | Self::QuantityMap => Value::Array(Vec::new()),
            Self::Integer(value, _, _) => value.into(),
            Self::Number(value, _, _) => value.into(),
            Self::Alignment(value) | Self::Color(value) => value.into(),
            Self::Map(_) => Value::Object(Default::default()),
        }
    }

    fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Toggle(_) => value.is_boolean(),
            Self::Text(_) => value.as_str().is_some_and(|text| text.len() <= 16 * 1024),
            Self::Integer(_, minimum, maximum) => value
                .as_i64()
                .is_some_and(|number| (minimum..=maximum).contains(&number)),
            Self::Number(_, minimum, maximum) => value
                .as_f64()
                .is_some_and(|number| (minimum..=maximum).contains(&number)),
            Self::Alignment(_) => matches!(value.as_str(), Some("left" | "center" | "right")),
            Self::Color(_) => {
                let number = value.as_u64().or_else(|| {
                    let text = value.as_str()?;
                    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
                        Some(hex) => u64::from_str_radix(hex, 16).ok(),
                        None => text.parse().ok(),
                    }
                });
                number.is_some_and(|rgb| rgb <= 0xffffff)
            }
            Self::QuantityMap => value.as_object().is_some_and(|entries| {
                entries.iter().all(|(key, value)| {
                    !key.trim().is_empty()
                        && key.len() <= 16 * 1024
                        && Self::Integer(1, 1, 255).accepts(value)
                })
            }),
            Self::List | Self::OptionalList => value.as_array().is_some_and(|entries| {
                entries.iter().all(|entry| {
                    entry
                        .as_str()
                        .is_some_and(|text| !text.trim().is_empty() && text.len() <= 16 * 1024)
                })
            }),
            Self::Map(list) => value.as_object().is_some_and(|entries| {
                let content = if list { Self::List } else { Self::Text("") };
                entries.iter().all(|(key, value)| {
                    !key.trim().is_empty() && key.len() <= 16 * 1024 && content.accepts(value)
                })
            }),
        }
    }
}

type Result<T> = std::result::Result<T, String>;

#[derive(Serialize)]
pub struct Field {
    key: &'static str,
    label: &'static str,
    kind: &'static str,
    value: Value,
    default: Option<Value>,
    minimum: Option<f64>,
    maximum: Option<f64>,
    group: Option<&'static str>,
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
    game_mod: Mod,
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
        return Err("Config exceeds 256 KiB".into());
    }
    String::from_utf8(bytes).map_err(|_| "Config must be UTF-8".into())
}

fn resolve(path: &Path, game_mod: Mod) -> Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.eq_ignore_ascii_case(game_mod.filename()))
        .ok_or_else(|| format!("Choose {}", game_mod.filename()))?;
    let folder = path.parent().ok_or("The config has no parent folder")?;
    let canonical = folder.canonicalize().map_err(|error| error.to_string())?;
    let metadata = fs::symlink_metadata(&canonical).map_err(|error| error.to_string())?;
    if !crate::import::directory(&metadata) {
        return Err("The config must be inside a regular directory".into());
    }
    Ok(canonical.join(name))
}

fn field_value<'a>(value: &'a Value, path: &str) -> Result<Option<&'a Value>> {
    let mut current = value;
    for name in path.split('.') {
        let fields = current
            .as_object()
            .ok_or_else(|| format!("Expected an object for {path}"))?;
        let Some(next) = fields.get(name) else {
            return Ok(None);
        };
        current = next;
    }
    Ok(Some(current))
}

impl Editor {
    pub fn load(path: &Path, game_mod: Mod) -> Result<Self> {
        let path = resolve(path, game_mod)?;
        let original = read(&path)?;
        let value = jsonc::parse(&original, game_mod.comments())
            .map_err(|error| format!("Invalid config: {error}"))?;
        value.as_object().ok_or("Expected a configuration object")?;
        for (key, _, kind) in game_mod.fields() {
            if field_value(&value, key)?.is_some_and(|value| {
                !(kind.accepts(value) || game_mod.comments() && value.is_null())
            }) {
                return Err(format!("Invalid value for {key}"));
            }
        }
        Ok(Self {
            game_mod,
            path,
            original,
            value,
            preview: None,
        })
    }

    pub fn view(&self) -> View {
        View {
            path: self.path.display().to_string(),
            fields: self
                .game_mod
                .fields()
                .iter()
                .map(|&(key, label, kind)| Field {
                    key,
                    label,
                    kind: kind.name(),
                    value: self.current(key, kind),
                    default: (!matches!(
                        kind,
                        Kind::Map(_) | Kind::QuantityMap | Kind::OptionalList
                    ))
                    .then(|| kind.default()),
                    minimum: match kind {
                        Kind::Integer(_, minimum, _) => Some(minimum as f64),
                        Kind::Number(_, minimum, _) => Some(minimum),
                        _ => None,
                    },
                    maximum: match kind {
                        Kind::Integer(_, _, maximum) => Some(maximum as f64),
                        Kind::Number(_, _, maximum) => Some(maximum),
                        _ => None,
                    },
                    group: match key.split_once('.').map(|(group, _)| group) {
                        Some("customCraftAmount") => Some("Custom craft quantities"),
                        Some("legendaryModTrackingConfig") => Some("Legendary mod tracking"),
                        Some("autoUseRepairKit") => Some("Automatic repair"),
                        Some("perkCardsConfig") => Some("Perk-card display"),
                        Some("uiConfig") => Some("Workbench layout"),
                        _ => None,
                    },
                })
                .collect(),
        }
    }

    fn current(&self, key: &str, kind: Kind) -> Value {
        let value = field_value(&self.value, key)
            .ok()
            .flatten()
            .filter(|value| !value.is_null());
        if matches!(kind, Kind::QuantityMap) {
            return Value::Array(
                value
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                    .map(|(name, quantity)| serde_json::json!([name, quantity]))
                    .collect(),
            );
        }
        value.cloned().unwrap_or_else(|| kind.default())
    }

    pub fn preview(&mut self, mut changes: BTreeMap<String, Value>) -> Result<Preview> {
        self.preview = None;
        for (key, value) in &changes {
            let (_, _, kind) = self
                .game_mod
                .fields()
                .iter()
                .find(|(field, _, _)| field == key)
                .ok_or_else(|| format!("Unknown configuration setting: {key}"))?;
            if !matches!(kind, Kind::QuantityMap) && !kind.accepts(value) {
                return Err(format!("Invalid value for {key}"));
            }
        }
        for (key, _, kind) in self.game_mod.fields() {
            if changes.get(*key).is_some_and(|new| {
                let current = self.current(key, *kind);
                if matches!(kind, Kind::Number(..)) {
                    new.as_f64() == current.as_f64()
                } else {
                    *new == current
                }
            }) {
                changes.remove(*key);
            }
        }
        if changes.is_empty() {
            return Err("No settings changed".into());
        }
        for (key, _, kind) in self.game_mod.fields() {
            if matches!(kind, Kind::QuantityMap) {
                let Some(value) = changes.get_mut(*key) else {
                    continue;
                };
                let mut object = serde_json::Map::new();
                let entries = value
                    .as_array()
                    .ok_or_else(|| format!("Invalid ordered entries for {key}"))?;
                for entry in entries {
                    let pair = entry
                        .as_array()
                        .filter(|pair| pair.len() == 2)
                        .ok_or("Expected a pattern and quantity")?;
                    let pattern = pair[0].as_str().ok_or("Expected a quantity pattern")?;
                    if object.insert(pattern.to_owned(), pair[1].clone()).is_some() {
                        return Err(format!("Duplicate quantity pattern: {pattern}"));
                    }
                }
                *value = Value::Object(object);
                if !kind.accepts(value) {
                    return Err(format!("Invalid value for {key}"));
                }
            }
        }
        let after = jsonc::edit(&self.original, self.game_mod.comments(), changes)?;
        jsonc::parse(&after, self.game_mod.comments())?;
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
        let value = jsonc::parse(&after, self.game_mod.comments())?;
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
        if resolve(&self.path, self.game_mod)? != self.path || read(&self.path)? != self.original {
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
        let path = folder.path().join(Mod::BetterInventory.filename());
        let original = "{\"debug\":true,\"future\":{\"value\":[1,2]}}\n";
        fs::write(&path, original).unwrap();
        let mut editor = Editor::load(&path, Mod::BetterInventory).unwrap();
        assert!(editor.apply("missing").is_err());
        assert!(editor
            .preview(BTreeMap::from([("future".into(), true.into())]))
            .is_err());
        let preview = editor
            .preview(BTreeMap::from([("disableScrollWrap".into(), true.into())]))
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
        let path = folder.path().join(Mod::BetterInventory.filename());
        fs::write(&path, "{}").unwrap();
        let mut editor = Editor::load(&path, Mod::BetterInventory).unwrap();
        let preview = editor
            .preview(BTreeMap::from([(
                "disableShiftHotkeys".into(),
                true.into(),
            )]))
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
    fn pipboy_edit_preserves_comments_and_unopened_settings() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(Mod::ImprovedPipboyStats.filename());
        let original = concat!(
            "{\n",
            "  // Display settings\n",
            "  \"CurrentlyText\": \" // a string, not a comment\",\n",
            "  /* Keep the path and annotations. */\n",
            "  \"CurveDataDirectories\": {\"Perk\": [\"../misc/one.json\"]} // trailing note\n",
            "}\n",
        );
        fs::write(&path, original).unwrap();
        let mut editor = Editor::load(&path, Mod::ImprovedPipboyStats).unwrap();
        assert_eq!(editor.view().fields.len(), 7);
        let patch = BTreeMap::from([
            ("CurrentlyText".into(), Value::from("\nActive:")),
            (
                "HidePerks".into(),
                serde_json::json!(["Super Duper", "Life Giver"]),
            ),
        ]);
        let preview = editor.preview(patch).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        editor.apply(&preview.id).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("// Display settings\r\n"));
        assert!(saved.contains("/* Keep the path and annotations. */"));
        assert!(saved.contains("\"CurveDataDirectories\": {\"Perk\": [\"../misc/one.json\"]}"));
        assert!(saved.contains("// trailing note"));
        let data = jsonc::parse(&saved, true).unwrap();
        assert_eq!(data["CurrentlyText"], "\nActive:");
        assert_eq!(data["HidePerks"][1], "Life Giver");
        assert!(!saved.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn pipboy_mappings_validate_keys_and_typed_values() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(Mod::ImprovedPipboyStats.filename());
        fs::write(&path, "{}").unwrap();
        let mut editor = Editor::load(&path, Mod::ImprovedPipboyStats).unwrap();
        let mapping = |key: &str, value| BTreeMap::from([(key.to_owned(), value)]);
        assert!(editor
            .preview(mapping("MapPerkNames", serde_json::json!({" ": "Name"})))
            .is_err());
        assert!(editor
            .preview(mapping(
                "CurveDataDirectories",
                serde_json::json!({"Perk": "path.json"})
            ))
            .is_err());
        let valid = serde_json::json!({"Perk": ["../misc/curvetables/example.json"]});
        let preview = editor
            .preview(mapping("CurveDataDirectories", valid.clone()))
            .unwrap();
        editor.apply(&preview.id).unwrap();
        assert_eq!(editor.value["CurveDataDirectories"], valid);
    }

    #[test]
    fn workbench_updates_nested_fields_and_keeps_pattern_order() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(Mod::ImprovedWorkbench.filename());
        let original = r#"{
  "customCraftAmount": {
    // Order matters when patterns overlap.
    "itemNames": {"z.*": 3, "a.*": 2},
    "futureOption": {"label": "preserve me"}
  },
  "perkCardsConfig": {"enabled": true}
}"#;
        fs::write(&path, original).unwrap();
        let mut editor = Editor::load(&path, Mod::ImprovedWorkbench).unwrap();
        assert_eq!(
            editor.current("customCraftAmount.itemNames", Kind::QuantityMap),
            serde_json::json!([["z.*", 3], ["a.*", 2]])
        );
        let invalid = BTreeMap::from([("defaultCraftAmount".into(), 256.into())]);
        assert!(editor.preview(invalid).is_err());
        let duplicate = BTreeMap::from([(
            "customCraftAmount.itemNames".into(),
            serde_json::json!([["same", 1], ["same", 2]]),
        )]);
        assert!(editor.preview(duplicate).is_err());
        let preview = editor
            .preview(BTreeMap::from([
                (
                    "customCraftAmount.itemNames".into(),
                    serde_json::json!([["z.*", 4], ["a.*", 2]]),
                ),
                ("customCraftAmount.enabled".into(), true.into()),
                ("legendaryModTrackingConfig.enabled".into(), false.into()),
            ]))
            .unwrap();
        assert!(preview.after.contains(r#""itemNames": {"z.*":4,"a.*":2}"#));
        assert!(preview
            .after
            .contains("// Order matters when patterns overlap."));
        assert!(preview
            .after
            .contains(r#""futureOption": {"label": "preserve me"}"#));
        assert!(preview
            .after
            .contains(r#""perkCardsConfig": {"enabled": true}"#));
        editor.apply(&preview.id).unwrap();
        assert_eq!(editor.value["legendaryModTrackingConfig"]["enabled"], false);
        assert_eq!(editor.value["customCraftAmount"]["enabled"], true);
    }

    #[test]
    fn rejects_invalid_values_and_non_config_names() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(Mod::BetterInventory.filename());
        fs::write(&path, r#"{"disableCategoryWeight":"false"}"#).unwrap();
        assert!(Editor::load(&path, Mod::BetterInventory).is_err());
        let other = folder.path().join("other.json");
        fs::write(&other, "{}").unwrap();
        assert!(Editor::load(&other, Mod::BetterInventory).is_err());
    }
}
