use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;
use vault_core::*;

const PW: &str = "кит луна забор семь";
const FAST: KdfParams = KdfParams { m_kib: 8 * 1024, t: 1, p: 1 };

fn new_vault() -> (TempDir, PathBuf, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.dat");
    let (vault, _) = Vault::create(&path, PW, FAST).unwrap();
    (dir, path, vault)
}

fn account(title: &str) -> EntryDraft {
    EntryDraft {
        title: title.into(),
        data: EntryData::Password {
            url: "github.com".into(),
            login: "octocat-login".into(),
            password: "S3cret-Пароль".into(),
            note: String::new(),
        },
        tags: vec![" work ".into(), "Work".into(), "".into()],
        custom: vec![CustomField { label: "PIN".into(), value: "7391-pin".into(), hidden: true }],
        favorite: false,
    }
}

#[test]
fn crud_survives_reopen() {
    let (_d, path, mut v) = new_vault();
    let a = v.add(account("GitHub")).unwrap();
    let b = v.add(account("GitLab")).unwrap();
    v.update(a, account("GitHub 2")).unwrap();
    v.set_favorite(a, true).unwrap();
    v.delete(b).unwrap();
    v.set_settings(Settings { clipboard_clear_secs: 45 }).unwrap();
    drop(v);

    let v = Vault::open(&path, PW).unwrap();
    assert_eq!(v.views().len(), 1);
    let e = v.entry(a).unwrap();
    assert_eq!(e.draft.title, "GitHub 2");
    assert_eq!(e.draft.tags, ["work"]);
    assert_eq!(e.field(FieldRef::Password).unwrap(), ("S3cret-Пароль", true));
    assert_eq!(e.field(FieldRef::Custom(0)).unwrap(), ("7391-pin", true));
    assert!(v.views()[0].favorite);
    assert_eq!(v.settings().clipboard_clear_secs, 45);
    assert!(matches!(v.entry(b), Err(Error::NotFound)));
}

#[test]
fn wrong_password_is_rejected() {
    let (_d, path, _v) = new_vault();
    assert!(matches!(Vault::open(&path, "неверный пароль"), Err(Error::WrongPassword)));
}

#[test]
fn nothing_readable_on_disk() {
    let (dir, _p, mut v) = new_vault();
    let id = v.add(account("GitHub")).unwrap();
    v.set_favorite(id, true).unwrap();
    for file in fs::read_dir(dir.path()).unwrap() {
        let bytes = fs::read(file.unwrap().path()).unwrap();
        for needle in ["GitHub", "octocat-login", "S3cret", "7391-pin", "github.com", "work", PW] {
            assert!(!bytes.windows(needle.len()).any(|w| w == needle.as_bytes()), "{needle}");
        }
    }
}

#[test]
fn any_changed_byte_is_detected() {
    let (_d, path, mut v) = new_vault();
    v.add(account("x")).unwrap();
    let good = fs::read(&path).unwrap();
    // Заголовок проверяем побайтно, тело — выборочно. Параметры KDF (10..22) отдельно:
    // их изменение может законно запустить тяжёлый Argon2.
    for i in (0..10).chain(22..98).chain((158..good.len()).step_by(37)).chain([good.len() - 1]) {
        let mut bad = good.clone();
        bad[i] ^= 1;
        fs::write(&path, &bad).unwrap();
        assert!(Vault::open(&path, PW).is_err(), "байт {i}");
    }
    let mut weaker = good.clone();
    weaker[14] = 2;
    fs::write(&path, &weaker).unwrap();
    assert!(Vault::open(&path, PW).is_err());
    for len in [0, 5, 9, 60, 97, 110, 157, 170, good.len() - 1] {
        fs::write(&path, &good[..len]).unwrap();
        assert!(Vault::open(&path, PW).is_err(), "длина {len}");
    }
}

#[test]
fn hostile_kdf_params_do_not_allocate() {
    let (_d, path, _v) = new_vault();
    let mut bytes = fs::read(&path).unwrap();
    bytes[10..14].copy_from_slice(&u32::MAX.to_le_bytes());
    fs::write(&path, bytes).unwrap();
    assert!(matches!(Vault::open(&path, PW), Err(Error::Corrupted)));
}

#[test]
fn every_save_is_encrypted_anew() {
    let (_d, path, mut v) = new_vault();
    let id = v.add(account("x")).unwrap();
    v.set_favorite(id, true).unwrap();
    let one = fs::read(&path).unwrap();
    v.set_favorite(id, true).unwrap();
    let two = fs::read(&path).unwrap();
    assert_eq!(one[..158], two[..158]);
    assert_ne!(one[158..170], two[158..170], "nonce повторился");
    assert_ne!(one[170..], two[170..]);
}

#[test]
fn change_password() {
    let (dir, path, mut v) = new_vault();
    v.add(account("x")).unwrap();
    let new = "совсем другой пароль";
    assert!(matches!(v.change_password("не тот пароль", new, FAST), Err(Error::WrongPassword)));
    assert!(matches!(v.change_password(PW, "короткий", FAST), Err(Error::WeakPassword(_))));
    v.change_password(PW, new, FAST).unwrap();
    assert!(!dir.path().join("vault.dat.bak").exists());
    v.add(account("y")).unwrap();
    drop(v);
    assert!(matches!(Vault::open(&path, PW), Err(Error::WrongPassword)));
    assert_eq!(Vault::open(&path, new).unwrap().views().len(), 2);
}

#[test]
fn create_never_overwrites() {
    let (_d, path, _v) = new_vault();
    assert!(matches!(Vault::create(&path, PW, FAST), Err(Error::AlreadyExists)));
}

#[test]
fn views_never_contain_secrets() {
    let (_d, _p, mut v) = new_vault();
    v.add(account("GitHub")).unwrap();
    let json = serde_json::to_string(&v.views()).unwrap();
    assert!(json.contains("octocat-login"));
    assert!(!json.contains("S3cret") && !json.contains("7391-pin"));
}

#[test]
fn invalid_drafts_are_rejected() {
    let (_d, _p, mut v) = new_vault();
    assert!(v.add(account("   ")).is_err());
    let mut d = account("x");
    d.custom[0].label.clear();
    assert!(v.add(d).is_err());
    let mut d = account("x");
    d.data = EntryData::Link { url: " ".into(), description: String::new() };
    assert!(v.add(d).is_err());
    let token = |expires_at: &str| EntryDraft {
        title: "t".into(),
        data: EntryData::Token {
            service: String::new(),
            token: "ghp_1".into(),
            expires_at: expires_at.into(),
            note: String::new(),
        },
        tags: vec![],
        custom: vec![],
        favorite: false,
    };
    assert!(v.add(token("завтра")).is_err());
    assert!(v.views().is_empty());
    v.add(token("2027-01-31")).unwrap();
}

#[cfg(unix)]
#[test]
fn failed_save_keeps_memory_and_disk_in_step() {
    let (dir, path, mut v) = new_vault();
    v.add(account("x")).unwrap();
    // Каталог на месте временного файла не даёт записать новую версию.
    fs::create_dir(dir.path().join("vault.dat.tmp")).unwrap();
    assert!(v.add(account("y")).is_err());
    assert_eq!(v.views().len(), 1);
    assert_eq!(Vault::open(&path, PW).unwrap().views().len(), 1);
}

#[test]
fn guessable_master_password_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.dat");
    assert!(matches!(Vault::create(&path, "1234567890", FAST), Err(Error::GuessablePassword)));
    assert!(!path.exists());
}

#[test]
fn recovery_code_sets_new_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.dat");
    let (mut v, code) = Vault::create(&path, PW, FAST).unwrap();
    v.add(account("GitHub")).unwrap();
    drop(v);

    let new = "чайник гроза велосипед мост";
    assert!(matches!(Vault::recover(&path, "0000-0000", new, FAST), Err(Error::WrongRecoveryCode)));
    assert!(matches!(Vault::recover(&path, PW, new, FAST), Err(Error::WrongRecoveryCode)));
    assert!(matches!(Vault::open(&path, &code), Err(Error::WrongPassword)));
    // Код вводят с бумаги: регистр и разделители не важны.
    let typed = code.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l");
    let (v, next) = Vault::recover(&path, &typed, new, FAST).unwrap();
    assert_eq!(v.views().len(), 1);
    drop(v);

    assert!(!dir.path().join("vault.dat.bak").exists());
    assert!(matches!(Vault::open(&path, PW), Err(Error::WrongPassword)));
    assert!(matches!(Vault::recover(&path, &code, new, FAST), Err(Error::WrongRecoveryCode)));
    assert_eq!(Vault::open(&path, new).unwrap().views().len(), 1);
    assert!(Vault::recover(&path, &next, PW, FAST).is_ok());
}

/// Файл записан версией 0.4.0, до кодов восстановления. Пароль в нём слабый по нынешним меркам.
#[test]
fn old_file_opens_and_upgrades() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.dat");
    fs::write(&path, include_bytes!("vault-0.4.0.dat")).unwrap();
    let old = "1234567890";
    assert!(matches!(Vault::recover(&path, "0", PW, FAST), Err(Error::NoRecovery)));

    let mut v = Vault::open(&path, old).unwrap();
    assert!(!v.has_recovery());
    v.add(account("новая")).unwrap();
    drop(v);
    let mut v = Vault::open(&path, old).unwrap();
    assert!(!v.has_recovery(), "обычное сохранение не меняет формат");
    let code = v.new_recovery_code(old, FAST).unwrap();
    assert!(v.has_recovery());
    drop(v);
    assert_eq!(Vault::open(&path, old).unwrap().views().len(), 2);
    assert_eq!(Vault::recover(&path, &code, PW, FAST).unwrap().0.views().len(), 2);
}

#[test]
fn deleted_entry_leaves_the_previous_copy_too() {
    let (dir, _p, mut v) = new_vault();
    let id = v.add(account("GitHub")).unwrap();
    v.set_favorite(id, true).unwrap();
    v.delete(id).unwrap();
    let bak = Vault::open(&dir.path().join("vault.dat.bak"), PW).unwrap();
    assert!(bak.views().is_empty());
}
