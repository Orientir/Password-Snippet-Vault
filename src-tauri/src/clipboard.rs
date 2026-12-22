use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use arboard::Clipboard;
#[cfg(target_os = "macos")]
use arboard::SetExtApple as _;
#[cfg(target_os = "linux")]
use arboard::SetExtLinux as _;
#[cfg(windows)]
use arboard::SetExtWindows as _;
use zeroize::Zeroizing;

#[derive(Default)]
struct Inner {
    /// Живёт всё время работы: в Linux содержимое буфера исчезает вместе с владельцем.
    clipboard: Option<Clipboard>,
    /// Секрет, который сейчас лежит в буфере и ждёт очистки.
    pending: Option<Zeroizing<String>>,
    /// Номер последнего копирования: старый таймер не должен стереть новое значение.
    generation: u64,
}

#[derive(Clone, Default)]
pub struct SecretClipboard(Arc<Mutex<Inner>>);

impl SecretClipboard {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn copy(&self, text: &str) -> Result<(), arboard::Error> {
        self.put(text, false).map(drop)
    }

    /// Копирует секрет мимо журнала буфера (Win+V, облако) и стирает его через `ttl`.
    pub fn copy_secret(&self, text: &str, ttl: Duration) -> Result<(), arboard::Error> {
        let generation = self.put(text, true)?;
        let this = self.clone();
        thread::spawn(move || {
            thread::sleep(ttl);
            // Буфер может быть на мгновение занят другой программой.
            for _ in 0..20 {
                let mut inner = this.inner();
                if inner.generation != generation || inner.clear_pending() {
                    return;
                }
                drop(inner);
                thread::sleep(Duration::from_millis(250));
            }
        });
        Ok(())
    }

    pub fn clear_now(&self) {
        self.inner().clear_pending();
    }

    fn put(&self, text: &str, secret: bool) -> Result<u64, arboard::Error> {
        let mut inner = self.inner();
        let set = inner.clipboard()?.set();
        if secret {
            private(set).text(text)?;
        } else {
            set.text(text)?;
        }
        inner.pending = secret.then(|| Zeroizing::new(text.to_owned()));
        inner.generation += 1;
        Ok(inner.generation)
    }
}

impl Inner {
    fn clipboard(&mut self) -> Result<&mut Clipboard, arboard::Error> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Clipboard::new()?);
        }
        Ok(self.clipboard.as_mut().expect("создан строкой выше"))
    }

    /// `false` означает, что буфер занят и стоит повторить. Чужое содержимое не трогаем.
    fn clear_pending(&mut self) -> bool {
        let Some(secret) = self.pending.take() else { return true };
        let Ok(clipboard) = self.clipboard() else { return true };
        let done = match clipboard.get_text().map(Zeroizing::new) {
            Ok(current) if *current == *secret => clipboard.clear().is_ok(),
            Ok(_) | Err(arboard::Error::ContentNotAvailable) => true,
            Err(_) => false,
        };
        if !done {
            self.pending = Some(secret);
        }
        done
    }
}

#[cfg(windows)]
fn private(set: arboard::Set<'_>) -> arboard::Set<'_> {
    set.exclude_from_monitoring().exclude_from_cloud().exclude_from_history()
}

#[cfg(not(windows))]
fn private(set: arboard::Set<'_>) -> arboard::Set<'_> {
    set.exclude_from_history()
}
