//! Настройки, нужные до разблокировки. Лежат открытым текстом, секретов в них нет.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hotkey: String,
    pub idle_lock_secs: u64,
    pub check_updates: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { hotkey: "Ctrl+Shift+Space".into(), idle_lock_secs: 15 * 60, check_updates: true }
    }
}

impl Config {
    /// Повреждённый файл не должен мешать запуску: берём значения по умолчанию.
    pub fn load(path: &Path) -> Self {
        fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, serde_json::to_vec_pretty(self)?)
    }
}
