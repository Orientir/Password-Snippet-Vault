//! Обновления с GitHub. Это единственное место, где приложение выходит в сеть.
//! Установщик запускается, только если его подпись сходится с ключом из `tauri.conf.json`.

use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{async_runtime, AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Error, UpdaterExt};

use crate::{tray, AppState};

const UPDATE_FOUND: &str = "update-found";
const FIRST_CHECK: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);

#[derive(Serialize)]
pub struct Available {
    version: String,
}

pub fn known(app: &AppHandle) -> Option<Available> {
    app.state::<AppState>().update().as_ref().map(|u| Available { version: u.version.clone() })
}

pub async fn check(app: &AppHandle) -> Result<Option<Available>, String> {
    let handle = app.clone();
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(60))
        // На Windows установщик завершает процесс сам, минуя обычный выход.
        .on_before_exit(move || {
            handle.state::<AppState>().wipe();
            handle.cleanup_before_exit();
        })
        .build()
        .map_err(describe)?;
    let update = match updater.check().await {
        Ok(update) => update,
        // Для этой системы сборок пока не выпускали.
        Err(Error::TargetNotFound(_) | Error::TargetsNotFound(_)) => None,
        Err(e) => return Err(describe(e)),
    };
    let found = update.is_some();
    *app.state::<AppState>().update() = update;
    let available = known(app);
    if found {
        if let Some(a) = &available {
            tray::announce_update(app, &a.version);
        }
        let _ = app.emit(UPDATE_FOUND, ());
    }
    Ok(available)
}

pub async fn install(app: &AppHandle) -> Result<(), String> {
    let update = app.state::<AppState>().update().clone().ok_or("обновление не найдено")?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(describe)?;
    app.restart()
}

pub fn watch(app: AppHandle) {
    thread::spawn(move || {
        thread::sleep(FIRST_CHECK);
        loop {
            if app.state::<AppState>().config().check_updates {
                // Без интернета это обычное дело: молча попробуем в следующий раз.
                let _ = async_runtime::block_on(check(&app));
            }
            thread::sleep(CHECK_EVERY);
        }
    });
}

fn describe(e: Error) -> String {
    match e {
        Error::ReleaseNotFound => "на GitHub пока нет выпуска с обновлением".into(),
        Error::Reqwest(_) | Error::Network(_) => "не удалось связаться с GitHub".into(),
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => {
            "подпись обновления не сошлась, поэтому оно не установлено".into()
        }
        e => format!("не удалось обновиться: {e}"),
    }
}
