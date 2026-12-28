pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("неверный мастер-пароль")]
    WrongPassword,
    #[error("файл хранилища повреждён или изменён")]
    Corrupted,
    #[error("файл создан более новой версией приложения")]
    UnsupportedVersion,
    #[error("мастер-пароль слишком короткий: нужно не меньше {0} символов")]
    WeakPassword(usize),
    #[error("такой мастер-пароль легко подобрать: возьмите четыре несвязанных слова или добавьте длины")]
    GuessablePassword,
    #[error("неверный код восстановления")]
    WrongRecoveryCode,
    #[error("для этого хранилища код восстановления не создавали")]
    NoRecovery,
    #[error("хранилище уже существует")]
    AlreadyExists,
    #[error("запись не найдена")]
    NotFound,
    #[error("{0}")]
    Invalid(&'static str),
    #[error("не удалось прочитать или записать файл хранилища: {0}")]
    Io(#[from] std::io::Error),
    #[error("системный генератор случайных чисел недоступен")]
    Random,
    #[error("не хватает памяти")]
    Memory,
    #[error("ошибка шифрования")]
    Crypto,
}
