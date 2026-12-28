use zeroize::Zeroizing;
use zxcvbn::{zxcvbn, Score};

/// Клавиши русской раскладки и латиница на тех же местах.
const RU: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";
const EN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";

/// Подберут ли пароль по словарям и типичным приёмам, если украдут файл.
/// Русский текст проверяется и как набранный в другой раскладке: `йцукен` это `qwerty`.
pub fn is_guessable(password: &str) -> bool {
    let weak = |p: &str| zxcvbn(p, &["snippet", "vault"]).score() < Score::Three;
    weak(password) || weak(&as_latin_keys(password))
}

fn as_latin_keys(password: &str) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(password.len()));
    for c in password.chars().flat_map(char::to_lowercase) {
        out.push(RU.chars().position(|r| r == c).and_then(|i| EN.chars().nth(i)).unwrap_or(c));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::is_guessable;

    #[test]
    fn common_passwords_are_guessable() {
        for bad in ["1234567890", "password123", "qwertyuiop", "йцукенгшщз", "Пароль12345", "aaaaaaaaaaaa", "snippetvault"] {
            assert!(is_guessable(bad), "{bad}");
        }
        for good in ["верный пароль 42", "кит луна забор семь", "correct horse battery staple", "k9$Vt!2mQx7z"] {
            assert!(!is_guessable(good), "{good}");
        }
    }
}
