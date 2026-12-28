use std::ops::{Deref, DerefMut};

use zeroize::Zeroize;

use crate::{Error, Result};

pub const KEY_LEN: usize = 32;

/// Ключ в отдельной странице памяти. Перемещение копирует только указатель, поэтому копий
/// ключа не остаётся. Windows не выгружает эту страницу в файл подкачки.
pub struct Secret(memory::Page);

impl Secret {
    pub fn new() -> Result<Self> {
        memory::Page::new().map(Self).ok_or(Error::Memory)
    }
}

impl Deref for Secret {
    type Target = [u8; KEY_LEN];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Secret {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// AES и Argon2 оставляют копии ключей на стеке потока, а поток живёт дальше.
/// Значение, созданное первым в функции, при выходе из неё затирает эту часть стека.
pub struct WipeStack;

impl Drop for WipeStack {
    #[inline(never)]
    fn drop(&mut self) {
        let mut used = [0u8; 32 * 1024];
        used.zeroize();
        std::hint::black_box(&used);
    }
}

#[cfg(windows)]
mod memory {
    use std::ops::{Deref, DerefMut};
    use std::ptr::null;

    use windows_sys::Win32::System::Memory::{
        VirtualAlloc, VirtualFree, VirtualLock, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
    };

    use super::KEY_LEN;

    const PAGE: usize = 4096;

    pub struct Page(*mut [u8; KEY_LEN]);

    // Страницей владеет только это значение.
    unsafe impl Send for Page {}
    unsafe impl Sync for Page {}

    impl Page {
        pub fn new() -> Option<Self> {
            let page = unsafe { VirtualAlloc(null(), PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
            if page.is_null() {
                return None;
            }
            // Если закрепить не удалось, работаем как без закрепления: открыть хранилище важнее.
            unsafe { VirtualLock(page, PAGE) };
            Some(Self(page.cast()))
        }
    }

    impl Deref for Page {
        type Target = [u8; KEY_LEN];
        fn deref(&self) -> &Self::Target {
            unsafe { &*self.0 }
        }
    }

    impl DerefMut for Page {
        fn deref_mut(&mut self) -> &mut Self::Target {
            unsafe { &mut *self.0 }
        }
    }

    impl Drop for Page {
        fn drop(&mut self) {
            // Закрепление снимается вместе с памятью.
            unsafe { VirtualFree(self.0.cast(), 0, MEM_RELEASE) };
        }
    }
}

#[cfg(not(windows))]
mod memory {
    use super::KEY_LEN;

    pub struct Page(Box<[u8; KEY_LEN]>);

    impl Page {
        pub fn new() -> Option<Self> {
            Some(Self(Box::new([0; KEY_LEN])))
        }
    }

    impl std::ops::Deref for Page {
        type Target = [u8; KEY_LEN];
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl std::ops::DerefMut for Page {
        fn deref_mut(&mut self) -> &mut Self::Target {
            &mut self.0
        }
    }
}
