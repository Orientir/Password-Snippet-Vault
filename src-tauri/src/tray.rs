use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager, Wry};

use crate::{launcher, lock_everywhere, show_main};

struct TrayMenu(Menu<Wry>);

/// Пункт меню для тех, у кого главное окно спрятано. Открывает его, а там видна кнопка установки.
pub fn announce_update(app: &AppHandle, version: &str) {
    let text = format!("Доступна версия {version}");
    let menu = &app.state::<TrayMenu>().0;
    if let Some(item) = menu.get("update").as_ref().and_then(|i| i.as_menuitem()) {
        let _ = item.set_text(text);
    } else if let Ok(item) = MenuItem::with_id(app, "update", text, true, None::<&str>) {
        let _ = menu.prepend(&item);
    }
}

pub fn create(app: &App) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Открыть")?,
            &item("launcher", "Быстрый доступ")?,
            &item("lock", "Заблокировать")?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Выйти")?,
        ],
    )?;
    TrayIconBuilder::with_id("tray")
        .icon(app.default_window_icon().expect("иконка задана в tauri.conf.json").clone())
        .tooltip("Snippet Vault")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" | "update" => show_main(app),
            "launcher" => launcher::toggle(app),
            "lock" => drop(lock_everywhere(app)),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(TrayMenu(menu));
    Ok(())
}
