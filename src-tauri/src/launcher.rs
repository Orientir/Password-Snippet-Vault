//! Мини-окно быстрого доступа. Создаётся скрытым при запуске, поэтому по хоткею
//! его остаётся только показать. После блокировки создаётся заново, см. `rebuild_windows`.

use std::sync::atomic::Ordering;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::AppState;

pub const LABEL: &str = "launcher";
const WIDTH: f64 = 320.0;
const HEIGHT: f64 = 430.0;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
        .title("Snippet Vault: быстрый доступ")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .general_autofill_enabled(false)
        .content_protected(true)
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(false) => {
            // WebView2 забирает фокус себе внутри того же окна, это не уход из него.
            #[cfg(windows)]
            if handle.get_webview_window(LABEL).is_some_and(|w| w.is_focused().unwrap_or(false)) {
                return;
            }
            if !pinned(&handle) {
                hide(&handle, false);
            }
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide(&handle, true);
        }
        _ => {}
    });
    Ok(())
}

pub fn toggle(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    if window.is_visible().unwrap_or(false) {
        if pinned(app) && !window.is_focused().unwrap_or(false) {
            let _ = window.set_focus();
        } else {
            hide(app, true);
        }
        return;
    }
    focus::remember(app);
    show(app);
}

pub fn show(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    place(app, &window);
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.emit_to(LABEL, "launcher-shown", ());
}

pub fn is_open(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// Пока заполняют форму, окно не прячется при уходе в другую программу: туда идут за данными.
fn pinned(app: &AppHandle) -> bool {
    app.state::<AppState>().launcher_pinned.load(Ordering::Relaxed)
}

/// `return_focus` возвращает фокус программе, из которой вызвали окно.
pub fn hide(app: &AppHandle, return_focus: bool) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    if !window.is_visible().unwrap_or(false) {
        return;
    }
    if return_focus {
        focus::restore(app);
    }
    let _ = window.hide();
}

/// Верхняя треть того экрана, где сейчас курсор.
fn place(app: &AppHandle, window: &WebviewWindow) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else { return };
    let (origin, size, scale) = (monitor.position(), monitor.size(), monitor.scale_factor());
    let x = origin.x as f64 + (size.width as f64 - WIDTH * scale) / 2.0;
    let y = origin.y as f64 + (size.height as f64 - HEIGHT * scale) / 3.0;
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// Включает сочетание из настроек. Ошибка не мешает запуску: её покажут настройки.
pub fn init_hotkey(app: &AppHandle) {
    let state = app.state::<AppState>();
    let hotkey = state.config().hotkey.clone();
    *state.hotkey_error() = parse(&hotkey).and_then(|s| register(app, s)).err();
}

pub fn change_hotkey(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let new = parse(hotkey)?;
    let old = parse(&state.config().hotkey).ok();
    let shortcuts = app.global_shortcut();
    if !shortcuts.is_registered(new) {
        register(app, new)?;
        if let Some(old) = old.filter(|o| *o != new && shortcuts.is_registered(*o)) {
            shortcuts.unregister(old).map_err(|e| e.to_string())?;
        }
    }
    *state.hotkey_error() = None;
    Ok(())
}

fn register(app: &AppHandle, shortcut: Shortcut) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(shortcut, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                toggle(app);
            }
        })
        .map_err(|_| "это сочетание уже занято другой программой".into())
}

fn parse(hotkey: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = hotkey.parse().map_err(|_| "не удалось распознать сочетание клавиш")?;
    let function_key = {
        use Code::*;
        matches!(shortcut.key, F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12)
    };
    // Обычная буква без модификатора перестала бы печататься во всех программах.
    if !function_key && !shortcut.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) {
        return Err("добавьте к сочетанию Ctrl, Alt или Win".into());
    }
    Ok(shortcut)
}

#[cfg(windows)]
mod focus {
    use std::sync::atomic::Ordering;

    use tauri::{AppHandle, Manager};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

    use crate::AppState;

    pub fn remember(app: &AppHandle) {
        let window = unsafe { GetForegroundWindow() };
        app.state::<AppState>().previous_window.store(window as isize, Ordering::Relaxed);
    }

    pub fn restore(app: &AppHandle) {
        let window = app.state::<AppState>().previous_window.swap(0, Ordering::Relaxed);
        if window != 0 {
            // Окно могли уже закрыть: тогда вызов просто ничего не сделает.
            unsafe { SetForegroundWindow(window as _) };
        }
    }
}

/// В Linux и macOS фокус возвращает сама система, когда окно скрывается.
#[cfg(not(windows))]
mod focus {
    use tauri::AppHandle;

    pub fn remember(_: &AppHandle) {}
    pub fn restore(_: &AppHandle) {}
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn hotkeys() {
        for good in ["Ctrl+Shift+Space", "Alt+Space", "Ctrl+Alt+KeyK", "Super+Digit1", "F9"] {
            assert!(parse(good).is_ok(), "{good}");
        }
        for bad in ["", "KeyA", "Shift+KeyA", "Ctrl+", "Ctrl+Чушь"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
