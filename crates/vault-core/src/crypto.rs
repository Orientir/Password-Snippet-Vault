//! Формат файла (все числа little-endian):
//!
//! ```text
//! magic[8] version:u16 m_kib:u32 t:u32 p:u32 salt[16]   <- AAD для ключа данных
//! key_nonce[12] wrapped_key[48]                         <- ключ данных под мастер-паролем
//! rec_nonce[12] rec_wrapped_key[48]                     <- он же под кодом восстановления, с версии 2
//! body_nonce[12] body[..]                               <- AAD: всё, что выше
//! ```
//!
//! Данные шифрует случайный ключ, а его шифруют ключи из мастер-пароля и из кода
//! восстановления (Argon2id). Поэтому сохранение записи не требует пересчёта Argon2.
//! Файлы версии 1 открываются как раньше и переходят на версию 2 при смене пароля
//! или создании кода восстановления.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

use crate::secret::{Secret, WipeStack, KEY_LEN};
use crate::{Error, Result};

const MAGIC: &[u8; 8] = b"SNVAULT\0";
const VERSION_NO_RECOVERY: u16 = 1;
const VERSION: u16 = 2;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

const PREFIX_LEN: usize = 8 + 2 + 4 * 3 + SALT_LEN;
const KEY_SLOT_LEN: usize = NONCE_LEN + KEY_LEN + TAG_LEN;
const V1_HEADER_LEN: usize = PREFIX_LEN + KEY_SLOT_LEN;
const HEADER_LEN: usize = V1_HEADER_LEN + KEY_SLOT_LEN;

/// Без похожих друг на друга знаков (нет I, L, O, U), чтобы код можно было переписать с бумаги.
const CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 32 знака по 5 бит: 160 случайных бит перебрать невозможно.
const CODE_CHARS: usize = 32;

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

/// Чем открывают файл.
#[derive(Clone, Copy)]
pub(crate) enum Unlock<'a> {
    Password(&'a str),
    RecoveryCode(&'a str),
}

/// Открытый ключ данных вместе с заголовком, который пишется в начало файла.
pub(crate) struct Keyring {
    header: Vec<u8>,
    data_key: Secret,
}

impl Keyring {
    /// Новый ключ данных под паролем и под новым кодом восстановления. Код возвращается один раз.
    pub fn create(password: &str, params: KdfParams) -> Result<(Self, Zeroizing<String>)> {
        let _wipe = WipeStack;
        let params = params.check()?;
        let mut prefix = [0u8; PREFIX_LEN];
        prefix[..8].copy_from_slice(MAGIC);
        prefix[8..10].copy_from_slice(&VERSION.to_le_bytes());
        prefix[10..14].copy_from_slice(&params.m_kib.to_le_bytes());
        prefix[14..18].copy_from_slice(&params.t.to_le_bytes());
        prefix[18..22].copy_from_slice(&params.p.to_le_bytes());
        fill_random(&mut prefix[22..])?;

        let mut data_key = Secret::new()?;
        fill_random(&mut data_key[..])?;
        let code = new_code()?;

        let mut header = Vec::with_capacity(HEADER_LEN);
        header.extend_from_slice(&prefix);
        header.extend(wrap(password, &prefix, &prefix, params, &data_key)?);
        header.extend(wrap(&normalize_code(&code), &prefix, &recovery_aad(&prefix), params, &data_key)?);
        Ok((Self { header, data_key }, code))
    }

    pub fn open(unlock: Unlock, file: &[u8]) -> Result<(Self, Zeroizing<Vec<u8>>)> {
        let _wipe = WipeStack;
        let (header_len, params) = parse_header(file)?;
        let (header, rest) = file.split_at(header_len);
        let prefix = &header[..PREFIX_LEN];
        let data_key = match unlock {
            Unlock::Password(password) => {
                unwrap(password, prefix, prefix, params, &header[PREFIX_LEN..V1_HEADER_LEN])?.ok_or(Error::WrongPassword)?
            }
            Unlock::RecoveryCode(_) if header_len == V1_HEADER_LEN => return Err(Error::NoRecovery),
            Unlock::RecoveryCode(code) => {
                let slot = &header[V1_HEADER_LEN..];
                unwrap(&normalize_code(code), prefix, &recovery_aad(prefix), params, slot)?.ok_or(Error::WrongRecoveryCode)?
            }
        };
        let (body_nonce, body) = rest.split_at(NONCE_LEN);
        let plain = decrypt(&data_key, body_nonce, header, body).ok_or(Error::Corrupted)?;
        Ok((Self { header: header.to_vec(), data_key }, plain))
    }

    pub fn has_recovery(&self) -> bool {
        self.header.len() == HEADER_LEN
    }

    /// Собирает полный файл. Для каждого сохранения берётся новый nonce.
    pub fn seal(&self, plain: &[u8]) -> Result<Vec<u8>> {
        let _wipe = WipeStack;
        let mut nonce = [0u8; NONCE_LEN];
        fill_random(&mut nonce)?;
        let body = encrypt(&self.data_key, &nonce, &self.header, plain)?;
        Ok([&self.header[..], &nonce, &body].concat())
    }
}

/// Длина заголовка и параметры KDF. Подлинность здесь ещё не проверена.
pub(crate) fn parse_header(file: &[u8]) -> Result<(usize, KdfParams)> {
    if file.len() < 10 || &file[..8] != MAGIC {
        return Err(Error::Corrupted);
    }
    let header_len = match u16::from_le_bytes([file[8], file[9]]) {
        VERSION_NO_RECOVERY => V1_HEADER_LEN,
        VERSION => HEADER_LEN,
        _ => return Err(Error::UnsupportedVersion),
    };
    if file.len() < header_len + NONCE_LEN + TAG_LEN {
        return Err(Error::Corrupted);
    }
    let u32_at = |i: usize| u32::from_le_bytes([file[i], file[i + 1], file[i + 2], file[i + 3]]);
    let params = KdfParams { m_kib: u32_at(10), t: u32_at(14), p: u32_at(18) }.check()?;
    Ok((header_len, params))
}

fn wrap(secret: &str, prefix: &[u8], aad: &[u8], params: KdfParams, data_key: &Secret) -> Result<Vec<u8>> {
    let mut slot = vec![0u8; NONCE_LEN];
    fill_random(&mut slot)?;
    let key = derive(secret, &prefix[22..], params)?;
    let wrapped = encrypt(&key, &slot, aad, &data_key[..])?;
    slot.extend(wrapped);
    Ok(slot)
}

/// `None`: секрет не подошёл.
fn unwrap(secret: &str, prefix: &[u8], aad: &[u8], params: KdfParams, slot: &[u8]) -> Result<Option<Secret>> {
    let (nonce, wrapped) = slot.split_at(NONCE_LEN);
    let key = derive(secret, &prefix[22..], params)?;
    let Some(plain) = decrypt(&key, nonce, aad, wrapped) else { return Ok(None) };
    let mut data_key = Secret::new()?;
    data_key.copy_from_slice(&plain);
    Ok(Some(data_key))
}

/// Своя AAD не даёт выдать ячейку кода за ячейку пароля и наоборот.
fn recovery_aad(prefix: &[u8]) -> Vec<u8> {
    [prefix, b"recovery"].concat()
}

fn new_code() -> Result<Zeroizing<String>> {
    let mut random = Zeroizing::new([0u8; CODE_CHARS]);
    fill_random(&mut random[..])?;
    let mut code = Zeroizing::new(String::with_capacity(CODE_CHARS + CODE_CHARS / 4));
    for (i, byte) in random.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            code.push('-');
        }
        code.push(CODE_ALPHABET[usize::from(byte % 32)] as char);
    }
    Ok(code)
}

/// Регистр, пробелы и дефисы не важны, а похожие знаки читаются как цифры.
fn normalize_code(code: &str) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(code.len()));
    for c in code.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '–' | '—')) {
        out.push(match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        });
    }
    out
}

fn fill_random(buf: &mut [u8]) -> Result<()> {
    getrandom::fill(buf).map_err(|_| Error::Random)
}

fn derive(password: &str, salt: &[u8], params: KdfParams) -> Result<Secret> {
    let params = Params::new(params.m_kib, params.t, params.p, Some(KEY_LEN)).map_err(|_| Error::Crypto)?;
    let mut key = Secret::new()?;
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
