//! Всё, что может вызвать интерфейс. Секрет уходит в окно только из `reveal_field`
//! и `get_entry`; копирование и открытие ссылок выполняются здесь, без показа значения.
//!
//! `(async)` уводит команду из главного потока: Argon2 и запись на диск иначе
//! подвешивали бы окно.

use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, State, Url};
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;
use vault_core::{Entry, EntryDraft, EntryView, FieldRef, KdfParams, Settings, Vault};
use zeroize::Zeroizing;

use crate::AppState;

type CmdResult<T> = Result<T, String>;

fn text(e: impl ToString) -> String {
    e.to_string()
}

impl AppState {
    fn with<T>(&self, f: impl FnOnce(&mut Vault) -> vault_core::Result<T>) -> CmdResult<T> {
        f(self.vault().as_mut().ok_or("хранилище заблокировано")?).map_err(text)
    }

    fn field(&self, id: Uuid, field: FieldRef) -> CmdResult<(Zeroizing<String>, bool)> {
        self.with(|v| {
            let (value, secret) = v.entry(id)?.field(field)?;
            Ok((Zeroizing::new(value.to_owned()), secret))
        })
    }
}

#[derive(Serialize)]
pub struct Status {
    exists: bool,
    unlocked: bool,
    path: String,
}

#[tauri::command(async)]
pub fn status(state: State<AppState>) -> Status {
    Status {
        exists: state.vault_path.exists(),
        unlocked: state.vault().is_some(),
        path: state.vault_path.display().to_string(),
    }
}

#[tauri::command(async)]
pub fn create_vault(state: State<AppState>, password: String) -> CmdResult<()> {
    let password = Zeroizing::new(password);
    let vault = Vault::create(&state.vault_path, &password, KdfParams::default()).map_err(text)?;
    *state.vault() = Some(vault);
    Ok(())
}

#[tauri::command(async)]
pub fn unlock(state: State<AppState>, password: String) -> CmdResult<()> {
    let password = Zeroizing::new(password);
    let vault = Vault::open(&state.vault_path, &password).map_err(text)?;
    *state.vault() = Some(vault);
    Ok(())
}

#[tauri::command(async)]
pub fn lock(state: State<AppState>) {
    state.vault().take();
}

#[tauri::command(async)]
pub fn list_entries(state: State<AppState>) -> CmdResult<Vec<EntryView>> {
    state.with(|v| Ok(v.views()))
}

/// Полная запись с секретами, нужна только форме правки.
#[tauri::command(async)]
pub fn get_entry(state: State<AppState>, id: Uuid) -> CmdResult<Entry> {
    state.with(|v| v.entry(id).cloned())
}

#[tauri::command(async)]
pub fn save_entry(state: State<AppState>, id: Option<Uuid>, draft: EntryDraft) -> CmdResult<Uuid> {
    state.with(|v| match id {
        Some(id) => v.update(id, draft).map(|_| id),
        None => v.add(draft),
    })
}

#[tauri::command(async)]
pub fn delete_entry(state: State<AppState>, id: Uuid) -> CmdResult<()> {
    state.with(|v| v.delete(id))
}

#[tauri::command(async)]
pub fn set_favorite(state: State<AppState>, id: Uuid, favorite: bool) -> CmdResult<()> {
    state.with(|v| v.set_favorite(id, favorite))
}

#[tauri::command(async)]
pub fn reveal_field(state: State<AppState>, id: Uuid, field: FieldRef) -> CmdResult<String> {
    state.field(id, field).map(|(value, _)| value.to_string())
}

/// Возвращает, через сколько секунд буфер очистится, или `None` для обычных полей.
#[tauri::command(async)]
pub fn copy_field(state: State<AppState>, id: Uuid, field: FieldRef) -> CmdResult<Option<u32>> {
    let (value, secret) = state.field(id, field)?;
    let copied = if secret {
        let secs = state.with(|v| Ok(v.settings().clipboard_clear_secs))?;
        state.clipboard.copy_secret(&value, Duration::from_secs(secs.into())).map(|_| Some(secs))
    } else {
        state.clipboard.copy(&value).map(|_| None)
    };
    copied.map_err(|e| format!("не удалось скопировать: {e}"))
}

#[tauri::command(async)]
pub fn open_url(app: AppHandle, state: State<AppState>, id: Uuid) -> CmdResult<()> {
    let (value, _) = state.field(id, FieldRef::Url)?;
    let url = web_url(&value).ok_or("открыть можно только адрес сайта (http или https)")?;
    app.opener().open_url(url, None::<&str>).map_err(|e| format!("не удалось открыть браузер: {e}"))
}

#[tauri::command(async)]
pub fn get_settings(state: State<AppState>) -> CmdResult<Settings> {
    state.with(|v| Ok(v.settings()))
}

#[tauri::command(async)]
pub fn set_settings(state: State<AppState>, settings: Settings) -> CmdResult<()> {
    state.with(|v| v.set_settings(settings))
}

#[tauri::command(async)]
pub fn change_password(state: State<AppState>, current: String, new: String) -> CmdResult<()> {
    let (current, new) = (Zeroizing::new(current), Zeroizing::new(new));
    state.with(|v| v.change_password(&current, &new, KdfParams::default()))
}

/// Пропускает только веб-адреса: `file:` или схема чужой программы из
/// записи не должны ничего запускать на компьютере.
fn web_url(value: &str) -> Option<String> {
    let value = value.trim();
    let full = if value.contains("://") { value.to_owned() } else { format!("https://{value}") };
    let url = Url::parse(&full).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::web_url;

    #[test]
    fn only_web_addresses_open() {
        assert_eq!(web_url("github.com/a").as_deref(), Some("https://github.com/a"));
        assert_eq!(web_url("http://localhost:3000").as_deref(), Some("http://localhost:3000/"));
        assert_eq!(web_url("example.com:8443/x").as_deref(), Some("https://example.com:8443/x"));
        for bad in ["file:///C:/Windows/System32/calc.exe", "javascript:alert(1)", "ms-settings://x", ""] {
            assert_eq!(web_url(bad), None, "{bad}");
        }
    }
}
