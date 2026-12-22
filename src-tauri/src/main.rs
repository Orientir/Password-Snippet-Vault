#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod commands;
mod config;
mod launcher;
mod tray;
mod updates;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime};

use tauri::{App, AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_updater::Update;
use vault_core::Vault;

use clipboard::SecretClipboard;
use config::Config;

/// Хранилище открыли, закрыли или изменили в другом окне.
const VAULT_CHANGED: &str = "vault-changed";

pub struct AppState {
    vault_path: PathBuf,
    config_path: PathBuf,
    vault: Mutex<Option<Vault>>,
    clipboard: SecretClipboard,
    config: Mutex<Config>,
    hotkey_error: Mutex<Option<String>>,
    update: Mutex<Option<Update>>,
    launcher_pinned: AtomicBool,
    /// Системное время, а не `Instant`: часы сна тоже должны считаться бездействием.
    last_used: Mutex<SystemTime>,
    #[cfg(windows)]
    previous_window: std::sync::atomic::AtomicIsize,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    fn new(app: &App) -> tauri::Result<Self> {
        let config_path = app.path().app_config_dir()?.join("config.json");
        Ok(Self {
            vault_path: app.path().app_data_dir()?.join("vault.dat"),
            config: Mutex::new(Config::load(&config_path)),
            config_path,
            vault: Mutex::default(),
            clipboard: SecretClipboard::default(),
            hotkey_error: Mutex::default(),
            update: Mutex::default(),
            launcher_pinned: AtomicBool::new(false),
            last_used: Mutex::new(SystemTime::now()),
            #[cfg(windows)]
            previous_window: Default::default(),
        })
    }

    fn vault(&self) -> MutexGuard<'_, Option<Vault>> {
        guard(&self.vault)
    }

    fn config(&self) -> MutexGuard<'_, Config> {
        guard(&self.config)
    }

    fn hotkey_error(&self) -> MutexGuard<'_, Option<String>> {
        guard(&self.hotkey_error)
    }

    fn update(&self) -> MutexGuard<'_, Option<Update>> {
        guard(&self.update)
    }

    /// Перед выходом: забыть ключ и убрать свой секрет из буфера.
    fn wipe(&self) {
        self.vault().take();
        self.clipboard.clear_now();
    }

    fn update_config(&self, change: impl FnOnce(&mut Config)) -> Result<(), String> {
        let mut config = self.config();
        change(&mut config);
        config.save(&self.config_path).map_err(|e| format!("не удалось сохранить настройки: {e}"))
    }

    fn touch(&self) {
        *guard(&self.last_used) = SystemTime::now();
    }

    fn idle_too_long(&self) -> bool {
        let limit = Duration::from_secs(self.config().idle_lock_secs);
        // Часы перевели назад: точного времени не знаем, безопаснее заблокировать.
        guard(&self.last_used).elapsed().map_or(true, |idle| idle >= limit)
    }
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn lock_everywhere(app: &AppHandle) {
    if app.state::<AppState>().vault().take().is_some() {
        let _ = app.emit(VAULT_CHANGED, ());
    }
}

/// Окно, из которого пришла команда, обновляется само.
fn notify_others(window: &WebviewWindow) {
    for label in window.app_handle().webview_windows().keys().filter(|l| *l != window.label()) {
        let _ = window.emit_to(label.as_str(), VAULT_CHANGED, ());
    }
}

fn create_main_window(app: &App) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("Snippet Vault")
        .inner_size(1040.0, 680.0)
        .min_inner_size(760.0, 480.0)
        // Иначе WebView2 запоминает введённое в формы в своём профиле на диске.
        .general_autofill_enabled(false)
        .build()?;
    let handle = window.clone();
    window.on_window_event(move |event| {
        // Крестик прячет окно в трей, выйти можно из меню трея.
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = handle.hide();
        }
    });
    Ok(())
}

fn watch_idle(app: AppHandle) {
    thread::spawn(move || loop {
        thread::sleep(Duration::from_secs(2));
        if app.state::<AppState>().idle_too_long() {
            lock_everywhere(&app);
        }
    });
}

fn main() {
    tauri::Builder::default()
        // Две копии приложения перезаписывали бы файл друг друга.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            app.manage(AppState::new(app)?);
            create_main_window(app)?;
            launcher::create(app)?;
            tray::create(app)?;
            launcher::init_hotkey(app.handle());
            watch_idle(app.handle().clone());
            updates::watch(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::create_vault,
            commands::unlock,
            commands::lock,
            commands::list_entries,
            commands::get_entry,
            commands::save_entry,
            commands::delete_entry,
            commands::set_favorite,
            commands::reveal_field,
            commands::copy_field,
            commands::open_url,
            commands::get_settings,
            commands::set_settings,
            commands::change_password,
            commands::get_config,
            commands::set_hotkey,
            commands::set_idle_lock,
            commands::set_check_updates,
            commands::get_update,
            commands::check_update,
            commands::install_update,
            commands::touch,
            commands::pin_launcher,
            commands::hide_launcher,
            commands::open_main,
        ])
        .build(tauri::generate_context!())
        .expect("не удалось запустить приложение")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<AppState>().wipe();
            }
        });
}
