use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::{CaptureItem, ClipItem, MemoItem, ThemeMode};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedData {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub clipboard: Vec<ClipItem>,
    #[serde(default)]
    pub memos: Vec<MemoItem>,
    #[serde(default)]
    pub captures: Vec<CaptureItem>,
    #[serde(default)]
    pub colors: Vec<String>,
}

impl Default for PersistedData {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            clipboard: Vec::new(),
            memos: Vec::new(),
            captures: Vec::new(),
            colors: Vec::new(),
        }
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let probe = dir.join(".halo-write-probe");
    if fs::write(&probe, b"").is_ok() {
        let _ = fs::remove_file(&probe);
        return Some(dir);
    }
    None
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = portable_dir() {
        return dir;
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("halo");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("halo");
    }
    PathBuf::from(".")
}

pub fn data_file() -> PathBuf {
    data_dir().join("halo-data.json")
}

pub fn captures_dir() -> PathBuf {
    let dir = data_dir().join("captures");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn load() -> PersistedData {
    let path = data_file();
    let Ok(raw) = fs::read_to_string(path) else {
        return PersistedData::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save(data: &PersistedData) {
    let path = data_file();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(data) {
        let _ = fs::write(path, json);
    }
}
