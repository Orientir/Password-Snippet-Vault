//! Настройки, нужные до разблокировки. Лежат открытым текстом, секретов в них нет.

use std::fs;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// От минуты до суток.
pub const IDLE_LOCK_SECS: RangeInclusive<u64> = 60..=24 * 3600;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hotkey: String,
    pub idle_lock_secs: u64,
    pub check_updates: bool,
    /// Куда складывать резервные копии. `None`: копии выключены.
    pub backup_dir: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self { hotkey: "Ctrl+Shift+Space".into(), idle_lock_secs: 15 * 60, check_updates: true, backup_dir: None }
    }
}

impl Config {
    /// Повреждённый файл не должен мешать запуску: берём значения по умолчанию.
    pub fn load(path: &Path) -> Self {
        let mut config: Self = fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // Файл открытый: огромное время в нём отключило бы автоблокировку.
        if !IDLE_LOCK_SECS.contains(&config.idle_lock_secs) {
            config.idle_lock_secs = Self::default().idle_lock_secs;
        }
        config
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn tampered_idle_time_is_ignored() {
        let path = std::env::temp_dir().join(format!("snippet-vault-config-{}.json", std::process::id()));
        std::fs::write(&path, r#"{"hotkey":"F9","idle_lock_secs":999999999}"#).unwrap();
        let config = Config::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!((config.hotkey.as_str(), config.idle_lock_secs), ("F9", 15 * 60));
    }
}
