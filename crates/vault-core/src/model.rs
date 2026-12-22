use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{Error, Result};

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntryData {
    Password { url: String, login: String, password: String, note: String },
    /// `expires_at` — дата `ГГГГ-ММ-ДД` или пустая строка.
    Token { service: String, token: String, expires_at: String, note: String },
    Link { url: String, description: String },
}

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct CustomField {
    pub label: String,
    pub value: String,
    pub hidden: bool,
}

/// То, что пользователь заполняет в форме.
#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct EntryDraft {
    pub title: String,
    #[serde(flatten)]
    pub data: EntryData,
    pub tags: Vec<String>,
    pub custom: Vec<CustomField>,
    pub favorite: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: Uuid,
    /// Миллисекунды Unix-времени.
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(flatten)]
    pub draft: EntryDraft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub clipboard_clear_secs: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { clipboard_clear_secs: 30 }
    }
}

impl Settings {
    pub(crate) fn check(self) -> Result<Self> {
        if (5..=600).contains(&self.clipboard_clear_secs) {
            Ok(self)
        } else {
            Err(Error::Invalid("Время очистки буфера должно быть от 5 до 600 секунд"))
        }
    }
}

/// Адрес поля внутри записи.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldRef {
    Url,
    Login,
    Password,
    Service,
    Token,
    ExpiresAt,
    Note,
    Description,
    Custom(usize),
}

/// Запись для показа в списке: у секретных полей `value` всегда `None`.
#[derive(Serialize)]
pub struct EntryView {
    pub id: Uuid,
    pub kind: &'static str,
    pub title: String,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub created_at: u64,
    pub updated_at: u64,
    pub fields: Vec<FieldView>,
}

#[derive(Serialize)]
pub struct FieldView {
    pub field: FieldRef,
    /// Только у пользовательских полей.
    pub label: Option<String>,
    pub secret: bool,
    pub value: Option<String>,
}

struct Field<'a> {
    at: FieldRef,
    label: Option<&'a str>,
    value: &'a str,
    secret: bool,
}

impl EntryDraft {
    pub(crate) fn normalize(&mut self) -> Result<()> {
        self.title = self.title.trim().to_owned();
        if self.title.is_empty() {
            return Err(Error::Invalid("Укажите название"));
        }
        match &mut self.data {
            EntryData::Password { url, .. } => *url = url.trim().to_owned(),
            EntryData::Link { url, .. } => {
                *url = url.trim().to_owned();
                if url.is_empty() {
                    return Err(Error::Invalid("Укажите адрес ссылки"));
                }
            }
            EntryData::Token { token, expires_at, .. } => {
                if token.is_empty() {
                    return Err(Error::Invalid("Укажите значение токена"));
                }
                if !expires_at.is_empty() && !is_date(expires_at) {
                    return Err(Error::Invalid("Срок действия нужен в формате ГГГГ-ММ-ДД"));
                }
            }
        }
        let mut tags: Vec<String> = Vec::new();
        for tag in &self.tags {
            let tag = tag.trim();
            if !tag.is_empty() && !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
                tags.push(tag.to_owned());
            }
        }
        self.tags = tags;
        self.custom.retain(|f| !(f.label.trim().is_empty() && f.value.is_empty()));
        if self.custom.iter().any(|f| f.label.trim().is_empty()) {
            return Err(Error::Invalid("Укажите название для каждого дополнительного поля"));
        }
        Ok(())
    }

    fn fields(&self) -> Vec<Field<'_>> {
        fn f(at: FieldRef, value: &str, secret: bool) -> Field<'_> {
            Field { at, label: None, value, secret }
        }
        let (mut fields, tail) = match &self.data {
            EntryData::Password { url, login, password, note } => (
                vec![
                    f(FieldRef::Login, login, false),
                    f(FieldRef::Password, password, true),
                    f(FieldRef::Url, url, false),
                ],
                f(FieldRef::Note, note, false),
            ),
            EntryData::Token { service, token, expires_at, note } => (
                vec![
                    f(FieldRef::Token, token, true),
                    f(FieldRef::Service, service, false),
                    f(FieldRef::ExpiresAt, expires_at, false),
                ],
                f(FieldRef::Note, note, false),
            ),
            EntryData::Link { url, description } => (
                vec![f(FieldRef::Url, url, false)],
                f(FieldRef::Description, description, false),
            ),
        };
        fields.extend(self.custom.iter().enumerate().map(|(i, c)| Field {
            at: FieldRef::Custom(i),
            label: Some(&c.label),
            value: &c.value,
            secret: c.hidden,
        }));
        fields.push(tail);
        fields.retain(|f| !f.value.is_empty());
        fields
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
}

impl Entry {
    /// Значение поля и признак секретности.
    pub fn field(&self, at: FieldRef) -> Result<(&str, bool)> {
        self.draft
            .fields()
            .into_iter()
            .find(|f| f.at == at)
            .map(|f| (f.value, f.secret))
            .ok_or(Error::NotFound)
    }

    pub fn view(&self) -> EntryView {
        EntryView {
            id: self.id,
            kind: match self.draft.data {
                EntryData::Password { .. } => "password",
                EntryData::Token { .. } => "token",
                EntryData::Link { .. } => "link",
            },
            title: self.draft.title.clone(),
            favorite: self.draft.favorite,
            tags: self.draft.tags.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            fields: self
                .draft
                .fields()
                .into_iter()
                .map(|f| FieldView {
                    field: f.at,
                    label: f.label.map(str::to_owned),
                    secret: f.secret,
                    value: (!f.secret).then(|| f.value.to_owned()),
                })
                .collect(),
        }
    }
}
