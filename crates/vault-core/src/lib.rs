//! Ядро хранилища. Не зависит от Tauri и интерфейса.

mod crypto;
mod error;
mod model;
mod vault;

pub use crypto::KdfParams;
pub use error::{Error, Result};
pub use model::{CustomField, Entry, EntryData, EntryDraft, EntryView, FieldRef, FieldView, Settings};
pub use vault::{Vault, MIN_MASTER_PASSWORD_CHARS};
