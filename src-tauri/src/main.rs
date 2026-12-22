#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod commands;

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use vault_core::Vault;

use clipboard::SecretClipboard;

pub struct AppState {
    vault_path: PathBuf,
    vault: Mutex<Option<Vault>>,
    clipboard: SecretClipboard,
}

impl AppState {
    fn vault(&self) -> MutexGuard<'_, Option<Vault>> {
        self.vault.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn main() {
    tauri::Builder::default()
        // Две копии приложения перезаписывали бы файл друг друга.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            app.manage(AppState {
                vault_path: app.path().app_data_dir()?.join("vault.dat"),
                vault: Mutex::new(None),
                clipboard: SecretClipboard::default(),
            });
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("Snippet Vault")
                .inner_size(1040.0, 680.0)
                .min_inner_size(760.0, 480.0)
                // Иначе WebView2 запоминает введённое в формы в своём профиле на диске.
                .general_autofill_enabled(false)
                .build()?;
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
        ])
        .build(tauri::generate_context!())
        .expect("не удалось запустить приложение")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                let state = app.state::<AppState>();
                state.vault().take();
                state.clipboard.clear_now();
            }
        });
}
