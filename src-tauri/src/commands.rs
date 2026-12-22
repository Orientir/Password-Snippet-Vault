//! Всё, что может вызвать интерфейс. Секрет уходит в окно только из `reveal_field`
//! и `get_entry`; копирование и открытие ссылок выполняются здесь, без показа значения.
//!
//! `(async)` уводит команду из главного потока: Argon2 и запись на диск иначе
//! подвешивали бы окно.

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, State, Url, WebviewWindow};
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;
use vault_core::{Entry, EntryDraft, EntryView, FieldRef, KdfParams, Settings, Vault};
use zeroize::Zeroizing;

use crate::config::Config;
use crate::updates::{self, Available};
use crate::{launcher, notify_others, show_main, AppState};

type CmdResult<T> = Result<T, String>;

fn text(e: impl ToString) -> String {
    e.to_string()
}

impl AppState {
    fn with<T>(&self, f: impl FnOnce(&mut Vault) -> vault_core::Result<T>) -> CmdResult<T> {
        self.touch();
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
pub fn create_vault(window: WebviewWindow, state: State<AppState>, password: String) -> CmdResult<()> {
    let password = Zeroizing::new(password);
    let vault = Vault::create(&state.vault_path, &password, KdfParams::default()).map_err(text)?;
    state.touch();
    *state.vault() = Some(vault);
    notify_others(&window);
    Ok(())
}

#[tauri::command(async)]
pub fn unlock(window: WebviewWindow, state: State<AppState>, password: String) -> CmdResult<()> {
    let password = Zeroizing::new(password);
    let vault = Vault::open(&state.vault_path, &password).map_err(text)?;
    state.touch();
    *state.vault() = Some(vault);
    notify_others(&window);
    Ok(())
}

#[tauri::command(async)]
pub fn lock(window: WebviewWindow, state: State<AppState>) {
    state.vault().take();
    notify_others(&window);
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
pub fn save_entry(
    window: WebviewWindow,
    state: State<AppState>,
    id: Option<Uuid>,
    draft: EntryDraft,
) -> CmdResult<Uuid> {
    let id = state.with(|v| match id {
        Some(id) => v.update(id, draft).map(|_| id),
        None => v.add(draft),
    })?;
    notify_others(&window);
    Ok(id)
}

#[tauri::command(async)]
pub fn delete_entry(window: WebviewWindow, state: State<AppState>, id: Uuid) -> CmdResult<()> {
    state.with(|v| v.delete(id))?;
    notify_others(&window);
    Ok(())
}

#[tauri::command(async)]
pub fn set_favorite(window: WebviewWindow, state: State<AppState>, id: Uuid, favorite: bool) -> CmdResult<()> {
    state.with(|v| v.set_favorite(id, favorite))?;
    notify_others(&window);
    Ok(())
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

#[derive(Serialize)]
pub struct AppConfig {
    #[serde(flatten)]
    config: Config,
    /// Почему сочетание сейчас не работает, например его заняла другая программа.
    hotkey_error: Option<String>,
    version: &'static str,
}

#[tauri::command(async)]
pub fn get_config(state: State<AppState>) -> AppConfig {
    AppConfig {
        config: state.config().clone(),
        hotkey_error: state.hotkey_error().clone(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[tauri::command(async)]
pub fn set_hotkey(app: AppHandle, state: State<AppState>, hotkey: String) -> CmdResult<()> {
    launcher::change_hotkey(&app, &hotkey)?;
    state.update_config(|c| c.hotkey = hotkey)
}

#[tauri::command(async)]
pub fn set_idle_lock(state: State<AppState>, secs: u64) -> CmdResult<()> {
    if !(60..=24 * 3600).contains(&secs) {
        return Err("время до блокировки должно быть от 1 минуты до суток".into());
    }
    state.update_config(|c| c.idle_lock_secs = secs)
}

#[tauri::command(async)]
pub fn set_check_updates(state: State<AppState>, enabled: bool) -> CmdResult<()> {
    state.update_config(|c| c.check_updates = enabled)
}

/// Уже найденное обновление, без обращения к сети.
#[tauri::command(async)]
pub fn get_update(app: AppHandle) -> Option<Available> {
    updates::known(&app)
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> CmdResult<Option<Available>> {
    updates::check(&app).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> CmdResult<()> {
    updates::install(&app).await
}

/// Сообщает, что пользователь работает с окном, и откладывает автоблокировку.
#[tauri::command(async)]
pub fn touch(state: State<AppState>) {
    state.touch();
}

#[tauri::command(async)]
pub fn pin_launcher(state: State<AppState>, pinned: bool) {
    state.launcher_pinned.store(pinned, Ordering::Relaxed);
}

#[tauri::command(async)]
pub fn hide_launcher(app: AppHandle, return_focus: bool) {
    launcher::hide(&app, return_focus);
}

#[tauri::command(async)]
pub fn open_main(app: AppHandle) {
    launcher::hide(&app, false);
    show_main(&app);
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
