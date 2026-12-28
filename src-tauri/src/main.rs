#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod clipboard;
mod commands;
mod config;
mod launcher;
mod memory;
mod system;
mod tray;
mod updates;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use tauri::{App, AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_updater::Update;
use vault_core::Vault;

use clipboard::SecretClipboard;
use config::Config;

#[global_allocator]
static ALLOCATOR: memory::WipingAllocator = memory::WipingAllocator;

/// Хранилище открыли, закрыли или изменили в другом окне.
const VAULT_CHANGED: &str = "vault-changed";
const MAIN: &str = "main";

pub struct AppState {
    vault_path: PathBuf,
    config_path: PathBuf,
    vault: Mutex<Option<Vault>>,
    clipboard: SecretClipboard,
    config: Mutex<Config>,
    hotkey_error: Mutex<Option<String>>,
    update: Mutex<Option<Update>>,
    launcher_pinned: AtomicBool,
    /// Пароль, которым открыли хранилище, легко подобрать.
    weak_password: AtomicBool,
    /// Windows закрыла память процесса от других программ.
    process_protected: bool,
    /// Почему последняя резервная копия не сохранилась.
    backup_error: Mutex<Option<String>>,
    /// Системное время, а не `Instant`: часы сна тоже должны считаться бездействием.
    last_used: Mutex<SystemTime>,
    #[cfg(windows)]
    previous_window: std::sync::atomic::AtomicIsize,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    fn new(app: &App, process_protected: bool) -> tauri::Result<Self> {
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
            weak_password: AtomicBool::new(false),
            process_protected,
            backup_error: Mutex::default(),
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

    fn backup_error(&self) -> MutexGuard<'_, Option<String>> {
        guard(&self.backup_error)
    }

    /// Копия после каждого изменения. Сбой не мешает работе, но виден в окне.
    fn back_up(&self) {
        let dir = self.config().backup_dir.clone();
        *self.backup_error() = dir.and_then(|dir| backup::save(&self.vault_path, &dir).err());
    }

    /// После смены пароля или кода: прежние копии открываются тем, что могли подсмотреть.
    /// Удаляем их, только если новая копия сохранилась.
    fn replace_backups(&self) {
        self.back_up();
        let dir = self.config().backup_dir.clone();
        let mut error = self.backup_error();
        if let (Some(dir), None) = (dir, &*error) {
            *error = backup::forget_old(&dir).err();
        }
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
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Возвращает поток, который закрывает окна с секретами.
fn lock_everywhere(app: &AppHandle) -> Option<JoinHandle<()>> {
    let state = app.state::<AppState>();
    state.vault().take()?;
    state.weak_password.store(false, Ordering::Relaxed);
    state.launcher_pinned.store(false, Ordering::Relaxed);
    let _ = app.emit(VAULT_CHANGED, ());
    Some(rebuild_windows(app.clone()))
}

/// Введённый мастер-пароль и показанные секреты остаются в памяти страницы, и стереть их
/// оттуда нельзя. Поэтому окна закрываются вместе со своими процессами и создаются заново.
/// Это нужно и при блокировке, и сразу после ввода мастер-пароля.
fn rebuild_windows(app: AppHandle) -> JoinHandle<()> {
    // Не в обработчике события: в Windows создание окна оттуда зависает.
    thread::spawn(move || {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _guard = guard(&ONE_AT_A_TIME);
        let old = app.get_webview_window(MAIN).map(|w| Placement::of(&w));
        // В мини-окне ввели пароль и ждут список, поэтому оно вернётся на экран.
        let launcher_open = app.state::<AppState>().vault().is_some() && launcher::is_open(&app);
        #[cfg(windows)]
        let browser = app.get_webview_window(MAIN).and_then(|w| system::BrowserProcess::of(&w));
        for window in app.webview_windows().values() {
            let _ = window.destroy();
        }
        for _ in 0..100 {
            if app.webview_windows().is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        // Через общий процесс WebView2 проходит всё, что ввели в окна. Новые окна, созданные
        // раньше его конца, продлили бы ему жизнь.
        #[cfg(windows)]
        if let Some(browser) = browser {
            browser.wait_for_exit(Duration::from_secs(5));
        }
        // Без окон приложение осталось бы в трее без возможности его открыть.
        if create_main_window(&app, old.unwrap_or_default()).and_then(|()| launcher::create(&app)).is_err() {
            app.restart();
        }
        if launcher_open {
            launcher::show(&app);
        }
    })
}

/// Где и как стояло главное окно.
#[derive(Default)]
struct Placement {
    hidden: bool,
    minimized: bool,
    maximized: bool,
    bounds: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>,
}

impl Placement {
    fn of(window: &WebviewWindow) -> Self {
        let (minimized, maximized) = (window.is_minimized().unwrap_or(false), window.is_maximized().unwrap_or(false));
        Self {
            hidden: !window.is_visible().unwrap_or(true),
            minimized,
            maximized,
            // У свёрнутого и развёрнутого окна это не его обычные размеры.
            bounds: (!minimized && !maximized)
                .then(|| Some((window.outer_position().ok()?, window.inner_size().ok()?)))
                .flatten(),
        }
    }
}

/// Окно, из которого пришла команда, обновляется само.
fn notify_others(window: &WebviewWindow) {
    for label in window.app_handle().webview_windows().keys().filter(|l| *l != window.label()) {
        let _ = window.emit_to(label.as_str(), VAULT_CHANGED, ());
    }
}

fn create_main_window(app: &AppHandle, at: Placement) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title("Snippet Vault")
        .inner_size(1040.0, 680.0)
        .min_inner_size(760.0, 480.0)
        // Иначе WebView2 запоминает введённое в формы в своём профиле на диске.
        .general_autofill_enabled(false)
        // На снимке и записи экрана вместо окна пусто.
        .content_protected(true)
        .visible(false)
        .build()?;
    if let Some((position, size)) = at.bounds {
        window.set_size(size)?;
        window.set_position(position)?;
    }
    if at.maximized {
        window.maximize()?;
    }
    if at.minimized {
        window.minimize()?;
    } else if !at.hidden {
        window.show()?;
    }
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
    let process_protected = system::harden();
    #[cfg(windows)]
    if let Some(code) = updates::elevated::run_if_requested() {
        std::process::exit(code);
    }
    tauri::Builder::default()
        // Две копии приложения перезаписывали бы файл друг друга.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            app.manage(AppState::new(app, process_protected)?);
            create_main_window(app.handle(), Placement::default())?;
            launcher::create(app.handle())?;
            tray::create(app)?;
            launcher::init_hotkey(app.handle());
            watch_idle(app.handle().clone());
            let handle = app.handle().clone();
            system::watch_session(move || {
                handle.state::<AppState>().clipboard.clear_now();
                // Перед сном Windows ждёт ответа: успеваем закрыть окна до записи памяти на диск.
                if let Some(closing) = lock_everywhere(&handle) {
                    let _ = closing.join();
                }
            });
            #[cfg(windows)]
            system::remove_old_copy(app.path().desktop_dir().ok().as_deref());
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
            commands::new_recovery_code,
            commands::recover,
            commands::copy_secret_text,
            commands::copy_recovery_code,
            commands::forget_typed,
            commands::choose_backup_dir,
            commands::stop_backups,
            commands::export_backup,
            commands::restore_backup,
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
        .run(|app, event| match event {
            // Окна на миг исчезают при блокировке, а выйти можно только из меню трея.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            RunEvent::Exit => app.state::<AppState>().wipe(),
            _ => {}
        });
}
