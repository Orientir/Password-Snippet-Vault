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
    let updater = app.updater_builder().timeout(Duration::from_secs(60)).build().map_err(describe)?;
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
    let bytes = update.download(|_, _| {}, || {}).await.map_err(describe)?;
    #[cfg(windows)]
    {
        let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
        let signature = update.signature.clone();
        async_runtime::spawn_blocking(move || elevated::request(&dir, &bytes, &signature)).await.map_err(|e| e.to_string())??;
        app.exit(0);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        update.install(bytes).map_err(describe)?;
        app.restart()
    }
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

/// Установщик просит права администратора. Сам скачанный файл с ними запускать нельзя: он лежит
/// в папке пользователя, и вирус успел бы его подменить. Поэтому права получает эта же программа
/// из Program Files: читает файл в память, проверяет подпись и кладёт проверенное рядом с собой.
#[cfg(windows)]
pub mod elevated {
    use std::error::Error;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::process::Command;
    use std::{env, fs};

    use base64::{engine::general_purpose::STANDARD, Engine};
    use minisign_verify::{PublicKey, Signature};
    use semver::Version;
    use windows_sys::core::w;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW;

    const FLAG: &str = "--install-update";
    const INSTALLER: &str = "update.bin";
    const SIGNATURE: &str = "update.sig";

    type Outcome<T> = Result<T, Box<dyn Error>>;

    /// Возвращается, когда установщик проверен и запущен.
    pub fn request(dir: &Path, installer: &[u8], signature: &str) -> Result<(), String> {
        let run = || -> Outcome<()> {
            fs::create_dir_all(dir)?;
            fs::write(dir.join(INSTALLER), installer)?;
            fs::write(dir.join(SIGNATURE), signature)?;
            run_as_admin(&env::current_exe()?, &format!("{FLAG} \"{}\"", dir.display()))
        };
        let result = run().map_err(|e| format!("не удалось обновиться: {e}"));
        for file in [INSTALLER, SIGNATURE] {
            let _ = fs::remove_file(dir.join(file));
        }
        result
    }

    fn run_as_admin(exe: &Path, args: &str) -> Outcome<()> {
        let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
        let (exe, args) = (wide(exe.as_os_str()), wide(args.as_ref()));
        unsafe {
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = size_of_val(&info) as u32;
            info.fMask = SEE_MASK_NOCLOSEPROCESS;
            info.lpVerb = w!("runas");
            info.lpFile = exe.as_ptr();
            info.lpParameters = args.as_ptr();
            info.nShow = SW_SHOW;
            if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
                return Err("Windows не дала права администратора".into());
            }
            let mut code = 1;
            WaitForSingleObject(info.hProcess, INFINITE);
            GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
            if code == 0 { Ok(()) } else { Err("обновление не прошло проверку".into()) }
        }
    }

    /// Код завершения, если программу запустили только ради установки обновления.
    pub fn run_if_requested() -> Option<i32> {
        let mut args = env::args_os().skip(1);
        if args.next()? != FLAG {
            return None;
        }
        Some(args.next().map_or(1, |dir| install(Path::new(&dir)).is_err().into()))
    }

    /// Здесь уже права администратора, а `from` мог подменить кто угодно: доверяем только подписи.
    fn install(from: &Path) -> Outcome<()> {
        // Читаем один раз и дальше работаем с тем, что в памяти.
        let bytes = fs::read(from.join(INSTALLER))?;
        let signature = Signature::decode(&from_base64(&fs::read_to_string(from.join(SIGNATURE))?)?)?;
        public_key()?.verify(&bytes, &signature, true)?;

        // Версия подписана вместе с файлом, поэтому вернуть старую дырявую сборку не выйдет.
        let signed = signature.trusted_comment().split('\t').find_map(|part| part.strip_prefix("version:"));
        if Version::parse(signed.ok_or("в подписи нет версии")?)? <= Version::parse(env!("CARGO_PKG_VERSION"))? {
            return Err("версия не новее установленной".into());
        }

        // Папка внутри Program Files, обычная программа писать туда не может.
        let dir = env::current_exe()?.parent().ok_or("нет папки")?.join("update");
        fs::create_dir_all(&dir)?;
        let setup = dir.join("setup.exe");
        fs::write(&setup, &bytes)?;
        Command::new(setup).args(["/P", "/UPDATE", "/R"]).spawn()?;
        Ok(())
    }

    /// Тот же ключ, которым пользуется проверка при скачивании.
    fn public_key() -> Outcome<PublicKey> {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))?;
        let key = config["plugins"]["updater"]["pubkey"].as_str().ok_or("нет ключа")?;
        Ok(PublicKey::decode(&from_base64(key)?)?)
    }

    fn from_base64(text: &str) -> Outcome<String> {
        Ok(String::from_utf8(STANDARD.decode(text.trim())?)?)
    }
}
