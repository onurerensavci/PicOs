//! Reads and changes Pico Launcher's /_pico/settings.json on the card, keeping every
//! other key as it is.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Map, Value};

pub fn path(card: &Path) -> PathBuf {
    card.join("_pico").join("settings.json")
}

fn read(card: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path(card))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub fn get_u64(card: &Path, key: &str) -> Option<u64> {
    read(card).get(key).and_then(|v| v.as_u64())
}

pub fn get_str(card: &Path, key: &str) -> Option<String> {
    read(card).get(key).and_then(|v| v.as_str()).map(String::from)
}

/// Sets `key` to `value`, or removes it for None.
pub fn set(card: &Path, key: &str, value: Option<Value>) -> Result<()> {
    let mut m = read(card);
    match value {
        Some(v) => {
            m.insert(key.to_string(), v);
        }
        None => {
            m.remove(key);
        }
    }
    let text = serde_json::to_string_pretty(&Value::Object(m))? + "\n";
    let p = path(card);
    std::fs::create_dir_all(p.parent().unwrap())?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
    let _ = std::fs::remove_file(&p);
    std::fs::rename(&tmp, &p)?;
    Ok(())
}
