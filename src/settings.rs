use crate::formats::Media;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Save {
    #[default]
    Both,
    Flux,
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Look {
    #[default]
    System,
    Light,
    Dark,
}

/// How to reach the drive and what it can do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drive {
    /// gw's drive name: A, B, or 0 to 3.
    pub unit: String,
    pub media: Media,
    /// Tracks the drive itself can reach: 40, 77 or 80.
    pub tracks: u32,
    pub rpm: Option<f64>,
    pub known: bool,
}

impl Default for Drive {
    fn default() -> Self {
        Drive { unit: "A".into(), media: Media::Three, tracks: 80, rpm: None, known: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub advanced: bool,
    pub look: Look,
    pub gw_path: Option<PathBuf>,
    pub device: String,
    pub drive: Drive,
    pub folder: Option<PathBuf>,
    pub save: Save,
    pub revs: u32,
    /// The longest Standard mode may spend on sectors it can't read. 0 skips recovery.
    pub recovery_minutes: u32,
    /// Advanced-mode choices, keyed by "command option".
    pub values: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            advanced: false,
            look: Look::System,
            gw_path: None,
            device: String::new(),
            drive: Drive::default(),
            folder: None,
            save: Save::Both,
            revs: 3,
            recovery_minutes: 5,
            values: BTreeMap::new(),
        }
    }
}

fn path() -> PathBuf {
    crate::gw::support_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let p = path();
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(p.parent().unwrap_or(&p))?;
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default())?;
            std::fs::rename(tmp, &p)
        };
        if let Err(e) = write() {
            eprintln!("Could not save settings: {e}");
        }
    }
}
