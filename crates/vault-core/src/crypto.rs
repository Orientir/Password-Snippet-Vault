//! Формат файла (все числа little-endian):
//!
//! ```text
//! magic[8] version:u16 m_kib:u32 t:u32 p:u32 salt[16]   <- AAD для ключа данных
//! key_nonce[12] wrapped_key[48]                         <- вместе с началом: AAD для данных
//! body_nonce[12] body[..]
//! ```
//!
//! Данные шифрует случайный ключ, а его шифрует ключ из мастер-пароля (Argon2id).
//! Поэтому сохранение записи не требует пересчёта Argon2, и позже можно добавить
//! второй способ разблокировки (Windows Hello / Touch ID), не перешифровывая данные.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

use crate::{Error, Result};

const MAGIC: &[u8; 8] = b"SNVAULT\0";
const VERSION: u16 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16;

const PREFIX_LEN: usize = 8 + 2 + 4 * 3 + SALT_LEN;
const KEY_SLOT_LEN: usize = NONCE_LEN + KEY_LEN + TAG_LEN;
const HEADER_LEN: usize = PREFIX_LEN + KEY_SLOT_LEN;

type Secret = Zeroizing<[u8; KEY_LEN]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Default for KdfParams {
    /// Вторая рекомендованная конфигурация RFC 9106: 64 МиБ, 3 прохода, 4 линии.
    fn default() -> Self {
        Self { m_kib: 64 * 1024, t: 3, p: 4 }
    }
}

impl KdfParams {
    /// Параметры читаются из файла до проверки подлинности, поэтому ограничены сверху:
    /// подменённый файл не должен заставить приложение занять всю память.
    fn check(self) -> Result<Self> {
        let ok = (8 * 1024..=1024 * 1024).contains(&self.m_kib)
            && (1..=20).contains(&self.t)
            && (1..=16).contains(&self.p);
        if ok { Ok(self) } else { Err(Error::Corrupted) }
    }
}

/// Открытый ключ данных вместе с заголовком, который пишется в начало файла.
pub(crate) struct Keyring {
    header: [u8; HEADER_LEN],
    data_key: Secret,
}

impl Keyring {
    pub fn create(password: &str, params: KdfParams) -> Result<Self> {
        let params = params.check()?;
        let mut header = [0u8; HEADER_LEN];
        header[..8].copy_from_slice(MAGIC);
        header[8..10].copy_from_slice(&VERSION.to_le_bytes());
        header[10..14].copy_from_slice(&params.m_kib.to_le_bytes());
        header[14..18].copy_from_slice(&params.t.to_le_bytes());
        header[18..22].copy_from_slice(&params.p.to_le_bytes());
        fill_random(&mut header[22..PREFIX_LEN + NONCE_LEN])?;

        let mut data_key = Secret::default();
        fill_random(&mut data_key[..])?;

        let (prefix, slot) = header.split_at_mut(PREFIX_LEN);
        let (nonce, wrapped) = slot.split_at_mut(NONCE_LEN);
        let master_key = derive(password, &prefix[22..], params)?;
        wrapped.copy_from_slice(&encrypt(&master_key, nonce, prefix, &data_key[..])?);
        Ok(Self { header, data_key })
    }

    pub fn open(password: &str, file: &[u8]) -> Result<(Self, Zeroizing<Vec<u8>>)> {
        if file.len() < 10 || &file[..8] != MAGIC {
            return Err(Error::Corrupted);
        }
        if u16::from_le_bytes([file[8], file[9]]) != VERSION {
            return Err(Error::UnsupportedVersion);
        }
        if file.len() < HEADER_LEN + NONCE_LEN + TAG_LEN {
            return Err(Error::Corrupted);
        }
        let u32_at = |i: usize| u32::from_le_bytes([file[i], file[i + 1], file[i + 2], file[i + 3]]);
        let params = KdfParams { m_kib: u32_at(10), t: u32_at(14), p: u32_at(18) }.check()?;

        let mut header = [0u8; HEADER_LEN];
        header.copy_from_slice(&file[..HEADER_LEN]);
        let (prefix, slot) = header.split_at(PREFIX_LEN);
        let (key_nonce, wrapped) = slot.split_at(NONCE_LEN);

        let master_key = derive(password, &prefix[22..], params)?;
        let unwrapped = decrypt(&master_key, key_nonce, prefix, wrapped).ok_or(Error::WrongPassword)?;
        let mut data_key = Secret::default();
        data_key.copy_from_slice(&unwrapped);

        let (body_nonce, body) = file[HEADER_LEN..].split_at(NONCE_LEN);
        let plain = decrypt(&data_key, body_nonce, &header, body).ok_or(Error::Corrupted)?;
        Ok((Self { header, data_key }, plain))
    }

    /// Собирает полный файл. Для каждого сохранения берётся новый nonce.
    pub fn seal(&self, plain: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0u8; NONCE_LEN];
        fill_random(&mut nonce)?;
        let body = encrypt(&self.data_key, &nonce, &self.header, plain)?;
        Ok([&self.header[..], &nonce, &body].concat())
    }
}

fn fill_random(buf: &mut [u8]) -> Result<()> {
    getrandom::fill(buf).map_err(|_| Error::Random)
}

fn derive(password: &str, salt: &[u8], params: KdfParams) -> Result<Secret> {
    let params = Params::new(params.m_kib, params.t, params.p, Some(KEY_LEN)).map_err(|_| Error::Crypto)?;
    let mut key = Secret::default();
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut key[..])
        .map_err(|_| Error::Crypto)?;
    Ok(key)
}

fn cipher(key: &Secret) -> Aes256Gcm {
    let key: &Key<Aes256Gcm> = (&**key).into();
    Aes256Gcm::new(key)
}

fn nonce(bytes: &[u8]) -> Nonce<aes_gcm::aead::consts::U12> {
    let bytes: [u8; NONCE_LEN] = bytes.try_into().expect("nonce всегда 12 байт");
    bytes.into()
}

fn encrypt(key: &Secret, n: &[u8], aad: &[u8], msg: &[u8]) -> Result<Vec<u8>> {
    cipher(key).encrypt(&nonce(n), Payload { msg, aad }).map_err(|_| Error::Crypto)
}

fn decrypt(key: &Secret, n: &[u8], aad: &[u8], msg: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    cipher(key).decrypt(&nonce(n), Payload { msg, aad }).ok().map(Zeroizing::new)
}
