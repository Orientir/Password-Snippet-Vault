//! Ядро хранилища. Не зависит от Tauri и интерфейса.

mod crypto;
mod error;
mod model;
mod secret;
mod strength;
mod vault;

pub use crypto::KdfParams;
pub use error::{Error, Result};
pub use model::{CustomField, Entry, EntryData, EntryDraft, EntryView, FieldRef, FieldView, Settings};
pub use strength::is_guessable;
pub use vault::{check_file, write_atomic, Vault, MIN_MASTER_PASSWORD_CHARS};
