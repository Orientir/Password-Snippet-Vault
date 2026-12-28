use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

use crate::crypto::{parse_header, KdfParams, Keyring, Unlock};
use crate::{is_guessable, Entry, EntryDraft, EntryView, Error, Result, Settings};

pub const MIN_MASTER_PASSWORD_CHARS: usize = 10;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Payload {
    #[serde(default)]
    settings: Settings,
    entries: Vec<Entry>,
}

/// Разблокированное хранилище. При `drop` ключ и записи затираются в памяти.
pub struct Vault {
    path: PathBuf,
    keyring: Keyring,
    payload: Payload,
}

impl Vault {
    /// Вместе с хранилищем возвращает код восстановления. Больше его нигде нет.
    pub fn create(path: &Path, password: &str, params: KdfParams) -> Result<(Self, Zeroizing<String>)> {
        check_password(password)?;
        if path.exists() {
            return Err(Error::AlreadyExists);
        }
        let (keyring, code) = Keyring::create(password, params)?;
        let vault = Self { path: path.to_owned(), keyring, payload: Payload::default() };
        write_atomic(&vault.path, &vault.keyring.seal(&to_json(&vault.payload)?)?)?;
        Ok((vault, code))
    }

    pub fn open(path: &Path, password: &str) -> Result<Self> {
        Self::unlock(path, Unlock::Password(password))
    }

    /// Открывает файл кодом и сразу задаёт новый пароль. Прежние пароль и код перестают действовать.
    pub fn recover(path: &Path, code: &str, new: &str, params: KdfParams) -> Result<(Self, Zeroizing<String>)> {
        check_password(new)?;
        let mut vault = Self::unlock(path, Unlock::RecoveryCode(code))?;
        let code = vault.rekey(new, params)?;
        Ok((vault, code))
    }

    fn unlock(path: &Path, unlock: Unlock) -> Result<Self> {
        let (keyring, plain) = Keyring::open(unlock, &fs::read(path)?)?;
        let payload = serde_json::from_slice(&plain).map_err(|_| Error::Corrupted)?;
        Ok(Self { path: path.to_owned(), keyring, payload })
    }

    /// Проверяет текущий пароль и перешифровывает всё новым ключом. Возвращает новый код восстановления.
    pub fn change_password(&mut self, current: &str, new: &str, params: KdfParams) -> Result<Zeroizing<String>> {
        check_password(new)?;
        self.verify(current)?;
        self.rekey(new, params)
    }

    /// Новый код вместо прежнего. Пароль остаётся тем же, даже если он слабее нынешних требований.
    pub fn new_recovery_code(&mut self, current: &str, params: KdfParams) -> Result<Zeroizing<String>> {
        self.verify(current)?;
        self.rekey(current, params)
    }

    pub fn has_recovery(&self) -> bool {
        self.keyring.has_recovery()
    }

    fn verify(&self, password: &str) -> Result<()> {
        Keyring::open(Unlock::Password(password), &fs::read(&self.path)?).map(drop)
    }

    fn rekey(&mut self, password: &str, params: KdfParams) -> Result<Zeroizing<String>> {
        let (keyring, code) = Keyring::create(password, params)?;
        let sealed = keyring.seal(&to_json(&self.payload)?)?;
        // Предыдущая копия открывается старым паролем, оставлять её нельзя.
        match fs::remove_file(sibling(&self.path, ".bak")) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        write_atomic(&self.path, &sealed)?;
        self.keyring = keyring;
        Ok(code)
    }

    pub fn views(&self) -> Vec<EntryView> {
        self.payload.entries.iter().map(Entry::view).collect()
    }

    pub fn entry(&self, id: Uuid) -> Result<&Entry> {
        self.payload.entries.iter().find(|e| e.id == id).ok_or(Error::NotFound)
    }

    pub fn add(&mut self, mut draft: EntryDraft) -> Result<Uuid> {
        draft.normalize()?;
        let (id, now) = (Uuid::new_v4(), now_ms());
        self.commit(|p| {
            p.entries.push(Entry { id, created_at: now, updated_at: now, draft });
            Ok(id)
        })
    }

    pub fn update(&mut self, id: Uuid, mut draft: EntryDraft) -> Result<()> {
        draft.normalize()?;
        self.commit(|p| {
            let entry = find_mut(p, id)?;
            entry.draft = draft;
            entry.updated_at = now_ms();
            Ok(())
        })
    }

    pub fn set_favorite(&mut self, id: Uuid, favorite: bool) -> Result<()> {
        self.commit(|p| {
            find_mut(p, id)?.draft.favorite = favorite;
            Ok(())
        })
    }

    pub fn delete(&mut self, id: Uuid) -> Result<()> {
        self.commit(|p| {
            let i = p.entries.iter().position(|e| e.id == id).ok_or(Error::NotFound)?;
            p.entries.remove(i);
            Ok(())
        })?;
        // Иначе удалённая запись осталась бы в предыдущей копии.
        fs::copy(&self.path, sibling(&self.path, ".bak"))?;
        Ok(())
    }

    pub fn settings(&self) -> Settings {
        self.payload.settings
    }

    pub fn set_settings(&mut self, settings: Settings) -> Result<()> {
        let settings = settings.check()?;
        self.commit(|p| {
            p.settings = settings;
            Ok(())
        })
    }

    /// Меняет копию и подставляет её только после успешной записи на диск,
    /// чтобы экран и файл никогда не расходились.
    fn commit<T>(&mut self, change: impl FnOnce(&mut Payload) -> Result<T>) -> Result<T> {
        let mut next = self.payload.clone();
        let out = change(&mut next)?;
        let sealed = self.keyring.seal(&to_json(&next)?)?;
        if self.path.exists() {
            fs::copy(&self.path, sibling(&self.path, ".bak"))?;
        }
        write_atomic(&self.path, &sealed)?;
        self.payload = next;
        Ok(out)
    }
}

fn find_mut(p: &mut Payload, id: Uuid) -> Result<&mut Entry> {
    p.entries.iter_mut().find(|e| e.id == id).ok_or(Error::NotFound)
}

fn check_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_MASTER_PASSWORD_CHARS {
        return Err(Error::WeakPassword(MIN_MASTER_PASSWORD_CHARS));
    }
    if is_guessable(password) {
        return Err(Error::GuessablePassword);
    }
    Ok(())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}

/// Похож ли файл на хранилище, которое умеет открыть эта версия. Пароль для этого не нужен.
pub fn check_file(bytes: &[u8]) -> Result<()> {
    parse_header(bytes).map(drop)
}

/// Пишет во временный файл рядом и переименовывает: при сбое остаётся прежняя версия.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = sibling(path, ".tmp");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

fn to_json(payload: &Payload) -> Result<Zeroizing<Vec<u8>>> {
    let mut out = WipingBuffer(Zeroizing::new(Vec::with_capacity(64 * 1024)));
    serde_json::to_writer(&mut out, payload).map_err(|_| Error::Crypto)?;
    Ok(out.0)
}

/// Обычный `Vec` при росте оставляет в куче незатёртую копию открытых данных.
struct WipingBuffer(Zeroizing<Vec<u8>>);

impl Write for WipingBuffer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let need = self.0.len() + data.len();
        if need > self.0.capacity() {
            let mut bigger = Vec::with_capacity(need.max(self.0.capacity() * 2));
            bigger.extend_from_slice(&self.0);
            self.0.zeroize();
            self.0 = Zeroizing::new(bigger);
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
