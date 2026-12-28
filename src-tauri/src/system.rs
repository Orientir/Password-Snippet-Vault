//! Защита средствами Windows. Она мешает обычным вирусам без прав администратора,
//! но не останавливает того, кто эти права получил.

/// Вызывается первой, пока нет ни окон, ни других потоков.
pub fn harden() {
    // Через эти переменные любая программа могла бы включить в окне режим отладки
    // и забрать из него пароли.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_ascii_uppercase().starts_with("WEBVIEW2_") {
            std::env::remove_var(name);
        }
    }
    #[cfg(windows)]
    windows::deny_memory_access();
}

#[cfg(windows)]
pub use windows::watch_session;

/// В Linux и macOS хранилище блокирует только таймер бездействия.
#[cfg(not(windows))]
pub fn watch_session(_: impl Fn() + Send + 'static) {}

#[cfg(windows)]
mod windows {
    use std::cell::OnceCell;
    use std::ptr::{null, null_mut};
    use std::thread;

    use windows_sys::core::{w, PCWSTR};
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, SetKernelObjectSecurity, TokenUser, DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, MSG, PBT_APMSUSPEND,
        WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_SESSION_LOCK,
    };

    const WATCHER: PCWSTR = w!("SnippetVaultSessionWatcher");

    /// Своему пользователю оставляет только SYNCHRONIZE, QUERY_LIMITED_INFORMATION и TERMINATE.
    /// Без явного запрета владельцу (OW) он мог бы вернуть себе остальные права.
    pub fn deny_memory_access() {
        let Some(user) = current_user_sid() else { return };
        let sddl: Vec<u16> = format!("D:P(A;;0x101001;;;{user})(A;;0x101001;;;OW)(A;;GA;;;SY)\0").encode_utf16().collect();
        unsafe {
            let mut descriptor = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            ) != 0
            {
                SetKernelObjectSecurity(GetCurrentProcess(), DACL_SECURITY_INFORMATION, descriptor);
                LocalFree(descriptor);
            }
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
