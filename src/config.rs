use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Config {
    pub sd: Option<PathBuf>,
    pub archive: Option<PathBuf>,
    pub rank: Option<PathBuf>,
    pub target: Option<PathBuf>,
    pub backup_dir: Option<PathBuf>,
    #[serde(default)]
    pub keep: Vec<String>,
    #[serde(default)]
    pub margin_mb: Option<u64>,
    #[serde(default)]
    pub keep_backups: Option<usize>,
    #[serde(default)]
    pub launcher_channel: crate::launcher::Channel,
    /// Look for a new PicOs version when the window opens.
    #[serde(default = "yes")]
    pub check_updates: bool,
    /// Back up the saves by themselves whenever a card is inserted.
    #[serde(default)]
    pub auto_backup: bool,
}

fn yes() -> bool {
    true
}

pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()).or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty())).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

pub fn data_dir() -> PathBuf {
    let dir = home().join("Documents").join("PicOs");
    // the app was called PicoTools: its folder, with the backups in it, moves over once
    let old = home().join("Documents").join("PicoTools");
    if !dir.exists() && old.is_dir() {
        let _ = std::fs::rename(&old, &dir);
    }
    dir
}

pub fn config_path() -> PathBuf {
    let file = data_dir().join("picos.json");
    let old = data_dir().join("picotools.json");
    if !file.exists() && old.is_file() {
        let _ = std::fs::rename(&old, &file);
    }
    file
}

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| serde_json::from_str("{}").unwrap())
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(config_path(), serde_json::to_string_pretty(self).unwrap_or_default());
    }
    pub fn backup_dir(&self) -> PathBuf {
        self.backup_dir.clone().unwrap_or_else(|| data_dir().join("SaveBackups"))
    }
    pub fn removed_dir(&self) -> PathBuf {
        data_dir().join("RemovedGames")
    }
}

pub fn default_target(card: &Path) -> PathBuf {
    for c in ["ROMs/DS", "Games", "roms/nds", "NDS"] {
        let p = card.join(c);
        if p.is_dir() {
            return p;
        }
    }
    card.to_path_buf()
}
