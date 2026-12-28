use zeroize::Zeroizing;
use zxcvbn::zxcvbn;

/// 10^12 вариантов: против Argon2id это десятки лет работы одной машины, а не часы.
const MIN_GUESSES_LOG10: f64 = 12.0;
/// zxcvbn не знает русских слов. Здесь 20 000 самых частых, частые выше: место в списке
/// и есть оценка того, на какой попытке слово подберут.
const COMMON_RU: &str = include_str!("common-ru.txt");
/// То, что в первую очередь попробуют против этого приложения.
const OWN_NAMES: [&str; 4] = ["snippet", "vault", "сниппет", "волт"];

/// Клавиши русской раскладки и латиница на тех же местах.
const RU: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";
const EN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";

/// Подберут ли пароль по словарям и типичным приёмам, если украдут файл.
/// Русский текст проверяется и как набранный в другой раскладке: `йцукен` это `qwerty`.
pub fn is_guessable(password: &str) -> bool {
    let password = Zeroizing::new(password.to_lowercase().replace('ё', "е"));
    let words: Vec<&str> = OWN_NAMES.into_iter().chain(COMMON_RU.lines()).collect();
    let typed: Vec<_> = words.iter().map(|w| as_latin_keys(w)).collect();
    let typed: Vec<&str> = typed.iter().map(|w| w.as_str()).collect();
    let weak = |p: &str, known: &[&str]| zxcvbn(p, known).guesses_log10() < MIN_GUESSES_LOG10;
    weak(&password, &words) || weak(&as_latin_keys(&password), &typed)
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
        for bad in [
            "1234567890", "password123", "qwertyuiop", "йцукенгшщз", "Пароль12345", "aaaaaaaaaaaa", "snippetvault",
            "Summer2026!!", "qwerty-123456", "Компания2026!", "НашаФирма2026", "любимаякошка", "люблютебя2024",
            "анастасия1990", "k.,bvfzrjirf",
        ] {
            assert!(is_guessable(bad), "{bad}");
        }
        for good in ["кит луна забор семь", "correct horse battery staple", "k9$Vt!2mQx7z"] {
            assert!(!is_guessable(good), "{good}");
        }
    }
}
