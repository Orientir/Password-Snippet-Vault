//! Защита средствами Windows. Она мешает обычным вирусам без прав администратора,
//! но не останавливает того, кто эти права получил.

/// Вызывается первой, пока нет ни окон, ни других потоков.
/// Возвращает `false`, если Windows не включила защиту процесса.
pub fn harden() -> bool {
    // Через эти переменные любая программа могла бы включить в окне режим отладки
    // и забрать из него пароли.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_ascii_uppercase().starts_with("WEBVIEW2_") {
            std::env::remove_var(name);
        }
    }
    #[cfg(windows)]
    return windows::protect_process();
    #[cfg(not(windows))]
    true
}

#[cfg(windows)]
pub use windows::{remove_old_copy, watch_session, BrowserProcess};

/// В Linux и macOS хранилище блокирует только таймер бездействия.
#[cfg(not(windows))]
pub fn watch_session(_: impl Fn() + Send + 'static) {}

#[cfg(windows)]
mod windows {
    use std::cell::OnceCell;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use std::sync::mpsc;
    use std::time::Duration;
    use std::{env, fs, thread};

    use tauri::webview::PlatformWebview;
    use tauri::WebviewWindow;

    use windows_sys::core::{w, PCWSTR};
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, SetKernelObjectSecurity, TokenUser, DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::ErrorReporting::{WerSetFlags, WER_FAULT_REPORTING_FLAG_NOHEAP};
    use windows_sys::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
    use windows_sys::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
    use windows_sys::Win32::System::SystemServices::PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, ProcessExtensionPointDisablePolicy, SetProcessMitigationPolicy,
        WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, MSG, PBT_APMSUSPEND,
        WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_SESSION_LOCK,
    };

    const WATCHER: PCWSTR = w!("SnippetVaultSessionWatcher");

    pub fn protect_process() -> bool {
        let closed = deny_memory_access();
        unsafe {
            // Чужие библиотеки больше не загрузятся сюда через SetWindowsHookEx и AppInit_DLLs.
            let mut policy: PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY = std::mem::zeroed();
            policy.Anonymous.Flags = 1; // DisableExtensionPoints
            let hooks_blocked = SetProcessMitigationPolicy(
                ProcessExtensionPointDisablePolicy,
                (&raw const policy).cast(),
                size_of_val(&policy),
            ) != 0;
            // В отчёт о сбое не попадёт куча, где лежат записи.
            let no_heap = WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP) == 0;
            closed && hooks_blocked && no_heap
        }
    }

    /// Своему пользователю оставляет только SYNCHRONIZE, QUERY_LIMITED_INFORMATION и TERMINATE.
    /// Без явного запрета владельцу (OW) он мог бы вернуть себе остальные права.
    fn deny_memory_access() -> bool {
        let Some(user) = current_user_sid() else { return false };
        let sddl: Vec<u16> = format!("D:P(A;;0x101001;;;{user})(A;;0x101001;;;OW)(A;;GA;;;SY)\0").encode_utf16().collect();
        unsafe {
            let mut descriptor = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            ) == 0
            {
                return false;
            }
            let ok = SetKernelObjectSecurity(GetCurrentProcess(), DACL_SECURITY_INFORMATION, descriptor) != 0;
            LocalFree(descriptor);
            ok
        }
    }

    fn current_user_sid() -> Option<String> {
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            // u64 даёт выравнивание, нужное TOKEN_USER; SID занимает не больше 68 байт.
            let mut buf = [0u64; 16];
            let mut len = 0;
            let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), size_of_val(&buf) as u32, &mut len);
            CloseHandle(token);
            let mut text = null_mut();
            if ok == 0 || ConvertSidToStringSidW((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text) == 0 {
                return None;
            }
            let chars = (0..).take_while(|i| *text.add(*i) != 0).count();
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, chars));
            LocalFree(text.cast());
            Some(sid)
        }
    }

    /// Процесс WebView2, общий для всех окон приложения.
    pub struct BrowserProcess(HANDLE);

    // Дескриптор процесса не привязан к потоку.
    unsafe impl Send for BrowserProcess {}

    impl BrowserProcess {
        pub fn of(window: &WebviewWindow) -> Option<Self> {
            let (send, receive) = mpsc::channel();
            let ask = move |webview: PlatformWebview| {
                let mut id = 0;
                let known = unsafe { webview.controller().CoreWebView2().and_then(|w| w.BrowserProcessId(&mut id)) };
                let _ = send.send(known.ok().map(|()| id));
            };
            window.with_webview(ask).ok()?;
            let id = receive.recv_timeout(Duration::from_secs(1)).ok()??;
            let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, id) };
            (!handle.is_null()).then_some(Self(handle))
        }

        pub fn wait_for_exit(&self, limit: Duration) {
            unsafe { WaitForSingleObject(self.0, limit.as_millis() as u32) };
        }
    }

    impl Drop for BrowserProcess {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Копия до версии 0.5 стояла в папке пользователя, где её могла подменить любая программа.
    /// Убираем её с обычными правами: установщику с правами администратора доверять этой папке нельзя.
    pub fn remove_old_copy(desktop: Option<&Path>) {
        let (Some(local), Some(roaming)) = (env::var_os("LOCALAPPDATA"), env::var_os("APPDATA")) else { return };
        let dir = Path::new(&local).join("Snippet Vault");
        if !dir.join("snippet-vault.exe").exists() && !dir.join("uninstall.exe").exists() {
            return;
        }
        for file in ["snippet-vault.exe", "uninstall.exe"] {
            let _ = fs::remove_file(dir.join(file));
        }
        let menu = Path::new(&roaming).join(r"Microsoft\Windows\Start Menu\Programs");
        for folder in [Some(menu.as_path()), desktop].into_iter().flatten() {
            let link = folder.join("Snippet Vault.lnk");
            if fs::read(&link).is_ok_and(|bytes| points_to(&bytes, &dir)) {
                let _ = fs::remove_file(link);
            }
        }
        // Папка удалится, только если пуста. Не вышло сейчас, попробуем при следующем запуске.
        if fs::remove_dir(&dir).is_ok() {
            let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Snippet Vault");
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key) };
        }
    }

    /// Ярлык хранит путь в UTF-16, а сам файл разбирать для этого не нужно.
    fn points_to(link: &[u8], dir: &Path) -> bool {
        let path: Vec<u8> = dir.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect();
        link.windows(path.len()).any(|part| part == path)
    }

    thread_local! {
        static ON_LOCK: OnceCell<Box<dyn Fn()>> = const { OnceCell::new() };
    }

    /// Вызывает `on_lock`, когда Windows блокируют или компьютер засыпает.
    pub fn watch_session(on_lock: impl Fn() + Send + 'static) {
        thread::spawn(move || unsafe {
            let _ = ON_LOCK.with(|f| f.set(Box::new(on_lock)));
            let class = WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: WATCHER, ..std::mem::zeroed() };
            RegisterClassW(&class);
            // Обычное невидимое окно: окна только для сообщений не узнают о сне.
            let window =
                CreateWindowExW(0, WATCHER, WATCHER, 0, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null());
            if window.is_null() {
                return;
            }
            WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        });
    }

    unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let locking = (message == WM_WTSSESSION_CHANGE && w == WTS_SESSION_LOCK as usize)
            || (message == WM_POWERBROADCAST && w == PBT_APMSUSPEND as usize);
        if locking {
            ON_LOCK.with(|f| f.get().map(|f| f()));
        }
        DefWindowProcW(window, message, w, l)
    }
}
