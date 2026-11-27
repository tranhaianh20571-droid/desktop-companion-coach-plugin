// Plugin-owned settings: hidden sidebar entries, quiz history, UI preferences.
// The host only stores bytes; this module owns the schema and its version.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const CURRENT_DATA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub hidden_entries: Value,
    #[serde(default)]
    pub quiz_history: Value,
    #[serde(default)]
    pub prefs: Value,
    #[serde(default = "current_version")]
    pub data_version: u32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn current_version() -> u32 {
    CURRENT_DATA_VERSION
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hidden_entries: Value::Array(Vec::new()),
            quiz_history: Value::Array(Vec::new()),
            prefs: Value::Object(Map::new()),
            data_version: CURRENT_DATA_VERSION,
            extra: Map::new(),
        }
    }
}

pub fn store(data_dir: &Path) -> PathBuf {
    data_dir.join("settings.json")
}

/// Missing file: defaults. Corrupt file: defaults (the UI can rebuild these).
/// A newer dataVersion is refused so an older plugin build never rewrites it.
pub fn load(data_dir: &Path) -> Result<Settings, String> {
    let path = store(data_dir);
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(Settings::default());
    };
    let Ok(settings) = serde_json::from_str::<Settings>(&text) else {
        return Ok(Settings::default());
    };
    if settings.data_version > CURRENT_DATA_VERSION {
        return Err("data_version_unsupported".into());
    }
    Ok(settings)
}

pub fn save(data_dir: &Path, mut settings: Settings) -> Result<(), String> {
    settings.data_version = CURRENT_DATA_VERSION;
    let path = store(data_dir);
    let dir = path.parent().ok_or("storage_error")?;
    fs::create_dir_all(dir).map_err(|_| "storage_error")?;
    let text = serde_json::to_string_pretty(&settings).map_err(|_| "storage_error")?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|_| "storage_error")?;
    fs::rename(&temp, path).map_err(|_| "storage_error".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_file_returns_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let settings = load(dir.path()).unwrap();
        assert_eq!(settings.data_version, CURRENT_DATA_VERSION);
        assert_eq!(settings.hidden_entries, json!([]));
    }

    #[test]
    fn round_trip_keeps_unknown_keys_and_version() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = load(dir.path()).unwrap();
        settings.quiz_history = json!([{ "kind": "quiz" }]);
        settings.extra.insert("future".into(), json!(1));
        save(dir.path(), settings).unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.quiz_history, json!([{ "kind": "quiz" }]));
        assert_eq!(loaded.extra.get("future"), Some(&json!(1)));
        assert_eq!(loaded.data_version, CURRENT_DATA_VERSION);
    }

    #[test]
    fn newer_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            store(dir.path()),
            r#"{ "dataVersion": 99, "prefs": {} }"#,
        )
        .unwrap();
        assert_eq!(
            load(dir.path()).unwrap_err(),
            "data_version_unsupported"
        );
    }
}
