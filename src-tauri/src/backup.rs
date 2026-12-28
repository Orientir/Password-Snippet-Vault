//! Копии хранилища в папке, которую выбрал пользователь: на сетевом диске или в облаке.
//! Копируется готовый зашифрованный файл, поэтому открыть копию без мастер-пароля нельзя.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use vault_core::{check_file, write_atomic};

/// Одна копия на день: испорченная сегодня запись не затрёт вчерашнюю.
const KEEP: usize = 14;
const EXTENSION: &str = "vault";

pub fn save(vault: &Path, dir: &Path) -> Result<(), String> {
    let text = |e: &dyn ToString| format!("не удалось сохранить резервную копию: {}", e.to_string());
    // Папку не создаём: если диск отключён, об этом нужно сказать, а не писать рядом.
    if !dir.is_dir() {
        return Err(text(&"папка недоступна"));
    }
    let prefix = prefix();
    let bytes = fs::read(vault).map_err(|e| text(&e))?;
    write_atomic(&dir.join(format!("{prefix}{}.{EXTENSION}", date(SystemTime::now()))), &bytes).map_err(|e| text(&e))?;
    prune(dir, &prefix).map_err(|e| text(&e))
}

/// Ставит копию на место хранилища. Прежний файл остаётся рядом под другим именем.
pub fn restore(copy: &Path, vault: &Path) -> Result<(), String> {
    let text = |e: &dyn ToString| format!("не удалось восстановить копию: {}", e.to_string());
    let bytes = fs::read(copy).map_err(|e| text(&e))?;
    check_file(&bytes).map_err(|_| "этот файл не похож на хранилище Snippet Vault")?;
    if vault.exists() {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        fs::copy(vault, vault.with_extension(format!("replaced-{secs}.dat"))).map_err(|e| text(&e))?;
    }
    write_atomic(vault, &bytes).map_err(|e| text(&e))
}

/// Удаляет свои прежние копии, кроме сегодняшней: она уже с новым паролем.
pub fn forget_old(dir: &Path) -> Result<(), String> {
    let prefix = prefix();
    let today = format!("{prefix}{}.{EXTENSION}", date(SystemTime::now()));
    mine(dir, &prefix)
        .and_then(|files| files.iter().filter(|p| !p.ends_with(&today)).try_for_each(fs::remove_file))
        .map_err(|e| format!("не удалось удалить копии с прежним паролем: {e}"))
}

/// В общей папке лежат копии разных людей и компьютеров, свои узнаём по началу имени.
fn prefix() -> String {
    let var = |names: [&str; 2]| names.iter().find_map(|n| std::env::var(n).ok()).unwrap_or_default();
    let clean = |s: String| s.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect::<String>();
    format!("snippet-vault-{}-{}-", clean(var(["USERNAME", "USER"])), clean(var(["COMPUTERNAME", "HOSTNAME"])))
}

/// От старых к новым.
fn mine(dir: &Path, prefix: &str) -> io::Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| is_mine(n, prefix)))
        .collect();
    files.sort();
    Ok(files)
}

fn prune(dir: &Path, prefix: &str) -> io::Result<()> {
    let mine = mine(dir, prefix)?;
    let extra = mine.len().saturating_sub(KEEP);
    mine[..extra].iter().try_for_each(fs::remove_file)
}

/// Ровно `<prefix>ГГГГ-ММ-ДД.vault`: ничего другого в чужой папке удалять нельзя.
fn is_mine(name: &str, prefix: &str) -> bool {
    let Some(date) = name.strip_prefix(prefix).and_then(|n| n.strip_suffix(&format!(".{EXTENSION}"))) else {
        return false;
    };
    date.len() == 10
        && date.bytes().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == b'-' } else { c.is_ascii_digit() })
}

/// Дата по UTC. Алгоритм civil_from_days Говарда Хиннанта.
fn date(at: SystemTime) -> String {
    let days = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64 + 719_468;
    let era = days / 146_097;
    let doe = days % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn only_own_old_copies_are_forgotten() {
        let dir = std::env::temp_dir().join(format!("sv-forget-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let old = dir.join(format!("{}2020-01-02.vault", prefix()));
        let today = dir.join(format!("{}{}.vault", prefix(), date(SystemTime::now())));
        let foreign = dir.join("snippet-vault-someone-else-2020-01-02.vault");
        for file in [&old, &today, &foreign] {
            fs::write(file, "").unwrap();
        }
        forget_old(&dir).unwrap();
        assert!(!old.exists() && today.exists() && foreign.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dates() {
        let at = |secs| date(UNIX_EPOCH + Duration::from_secs(secs));
        assert_eq!(at(0), "1970-01-01");
        assert_eq!(at(951_782_400), "2000-02-29");
        assert_eq!(at(1_798_464_205), "2026-12-28");
        assert_eq!(at(1_798_761_599), "2026-12-31");
    }

    #[test]
    fn prune_keeps_recent_and_foreign_files() {
        let dir = std::env::temp_dir().join(format!("snippet-vault-prune-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for day in 1..=20 {
            fs::write(dir.join(format!("me-2026-01-{day:02}.vault")), "").unwrap();
        }
        for foreign in ["you-2026-01-01.vault", "me-2026-01-01.txt", "me-pc-2026-01-01.vault", "me-notes.vault"] {
            fs::write(dir.join(foreign), "").unwrap();
        }
        prune(&dir, "me-").unwrap();
        let left = fs::read_dir(&dir).unwrap().count();
        let oldest = dir.join("me-2026-01-07.vault").exists() && !dir.join("me-2026-01-06.vault").exists();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, KEEP + 4);
        assert!(oldest);
    }
}
