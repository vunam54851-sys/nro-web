use super::*;
use crate::store::Vault;
use std::{fs, path::PathBuf};

const PASSWORD: &str = "synthetic-bootstrap-test-password";

fn scratch() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target")
        .join(format!("bootstrap-test-{}", auth::token()));
    fs::create_dir_all(&dir).unwrap();
    dir
}
fn owner() -> Result<Owner, String> {
    owner_from_env(|name| Ok((name == "NRO_ADMIN_PASSWORD").then(|| PASSWORD.to_string())))
}

#[test]
fn empty_volume_bootstraps_nested_key_and_restart_never_reads_env_or_changes_data() {
    let dir = scratch();
    let key = dir.join("nested/keys/vault.key");
    let (vault, mut state, report) = Vault::bootstrap(&dir, &key, owner).unwrap();
    assert!(report.key_created && report.admin_created);
    assert_eq!(state.owner.username, "admin");
    assert!(auth::verify(PASSWORD, &state.owner.password_hash));
    state
        .presets
        .presets
        .get_mut("default_farm")
        .unwrap()
        .settings
        .reconnect_wait_minutes = 11;
    vault.save(&state).unwrap();
    let before_key = fs::read(&key).unwrap();
    let before_vault = fs::read(dir.join("dashboard.vault")).unwrap();
    let (_, loaded, report) = Vault::bootstrap(&dir, &key, || {
        panic!("Initialized vault must ignore all admin env")
    })
    .unwrap();
    assert!(!report.key_created && !report.admin_created);
    assert_eq!(
        loaded.presets.presets["default_farm"]
            .settings
            .reconnect_wait_minutes,
        11
    );
    assert!(fs::read(&key).unwrap() == before_key);
    assert!(fs::read(dir.join("dashboard.vault")).unwrap() == before_vault);
    assert!(auth::verify(PASSWORD, &loaded.owner.password_hash));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&key).unwrap().permissions().mode() & 0o077, 0);
        assert_eq!(
            fs::metadata(dir.join("dashboard.vault"))
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
    }
}

#[test]
fn existing_key_without_vault_is_preserved_and_cli_setup_stays_exclusive() {
    let dir = scratch();
    let key = dir.join("vault.key");
    fs::write(&key, [42u8; 32]).unwrap();
    let (_, state, report) = Vault::bootstrap(&dir, &key, owner).unwrap();
    assert!(!report.key_created && report.admin_created);
    assert!(auth::verify(PASSWORD, &state.owner.password_hash));
    let before = fs::read(dir.join("dashboard.vault")).unwrap();
    assert!(Vault::initialize(&dir, &key, owner().unwrap()).is_err());
    assert!(fs::read(&key).unwrap() == [42u8; 32]);
    assert!(fs::read(dir.join("dashboard.vault")).unwrap() == before);
}

#[test]
fn missing_or_invalid_bootstrap_credentials_never_create_key_or_vault() {
    for password in [None, Some(""), Some("short")] {
        let dir = scratch();
        let key = dir.join("vault.key");
        let result = Vault::bootstrap(&dir, &key, || {
            owner_from_env(|name| {
                Ok(if name == "NRO_ADMIN_PASSWORD" {
                    password.map(str::to_string)
                } else {
                    None
                })
            })
        });
        assert!(result.is_err());
        assert!(!key.exists());
        assert!(!dir.join("dashboard.vault").exists());
    }
    for username in ["", "ab", "contains space", "user/../other"] {
        assert!(owner_from_env(|name| Ok(Some(
            if name == "NRO_ADMIN_USERNAME" {
                username
            } else {
                PASSWORD
            }
            .to_string()
        )))
        .is_err());
    }
    assert!(owner_from_env(|_| Err("synthetic env read failure".into())).is_err());
    assert!(owner_from_env(|name| Ok(Some(
        if name == "NRO_ADMIN_USERNAME" {
            "custom.owner"
        } else {
            PASSWORD
        }
        .to_string()
    )))
    .is_ok());
}

#[test]
fn existing_vault_missing_wrong_or_corrupt_key_never_bootstraps_or_overwrites() {
    let dir = scratch();
    let key = dir.join("vault.key");
    Vault::initialize(&dir, &key, owner().unwrap()).unwrap();
    let original_key = fs::read(&key).unwrap();
    let original_vault = fs::read(dir.join("dashboard.vault")).unwrap();
    // Only disposable fixture files in this test are changed.
    fs::remove_file(&key).unwrap();
    assert!(Vault::bootstrap(&dir, &key, || panic!(
        "Must not reinitialize missing-key vault"
    ))
    .is_err());
    assert!(!key.exists());
    fs::write(&key, [21u8; 32]).unwrap();
    assert!(Vault::bootstrap(&dir, &key, || panic!("Must not reset owner on wrong key")).is_err());
    assert!(fs::read(&key).unwrap() == [21u8; 32]);
    fs::write(&key, &original_key).unwrap();
    let mut corrupt = original_vault.clone();
    corrupt[25] ^= 1;
    fs::write(dir.join("dashboard.vault"), &corrupt).unwrap();
    assert!(Vault::bootstrap(&dir, &key, || panic!("Corruption is not a fresh install")).is_err());
    assert!(fs::read(dir.join("dashboard.vault")).unwrap() == corrupt);
    assert!(fs::read(&key).unwrap() == original_key);
    fs::write(dir.join("dashboard.vault"), &original_vault).unwrap();
    assert!(Vault::open(&dir, &key).unwrap().load().is_ok());
}

#[test]
fn invalid_existing_key_and_unwritable_key_parent_fail_without_fallback_or_vault_creation() {
    let dir = scratch();
    let key = dir.join("vault.key");
    fs::write(&key, b"synthetic invalid key").unwrap();
    assert!(Vault::bootstrap(&dir, &key, owner).is_err());
    assert!(fs::read(&key).unwrap() == b"synthetic invalid key");
    assert!(!dir.join("dashboard.vault").exists());
    let dir = scratch();
    let blocked = dir.join("not-a-directory");
    fs::write(&blocked, b"fixture").unwrap();
    assert!(Vault::bootstrap(&dir, &blocked.join("vault.key"), owner).is_err());
    assert!(!dir.join("dashboard.vault").exists());
    assert!(!dir.join("vault.key").exists());
}
