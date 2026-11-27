//! Portable desktop/web backup. Game passwords are deliberately included.
use crate::{AccountConfig, AccountsFile, PresetConfig, PresetsFile, ServerEndpoint};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_TRANSFER_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub struct AccountBundle {
    pub format: String,
    pub version: u32,
    pub accounts: Vec<AccountConfig>,
    pub servers: BTreeMap<String, ServerEndpoint>,
    pub presets: BTreeMap<String, PresetConfig>,
}

#[derive(Clone, Serialize)]
pub struct ImportReport {
    pub added: usize,
    pub updated: usize,
    pub presets: usize,
}

pub fn export(
    accounts: &AccountsFile,
    presets: &PresetsFile,
    ids: &[String],
) -> Result<AccountBundle, String> {
    if ids
        .iter()
        .any(|id| !accounts.accounts.iter().any(|a| &a.id == id))
    {
        return Err("Unknown account ID".into());
    }
    Ok(AccountBundle {
        format: "nro-accounts".into(),
        version: 1,
        accounts: accounts
            .accounts
            .iter()
            .filter(|a| ids.is_empty() || ids.contains(&a.id))
            .cloned()
            .collect(),
        servers: accounts.servers.clone(),
        presets: presets.presets.clone(),
    })
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

pub fn prepare_import(
    json: &str,
    accounts: &AccountsFile,
    presets: &PresetsFile,
) -> Result<(AccountsFile, PresetsFile, ImportReport, Vec<String>), String> {
    if json.len() > MAX_TRANSFER_BYTES {
        return Err("JSON exceeds 16 MiB".into());
    }
    // Do not echo serde errors: malformed source lines may contain passwords.
    let bundle: AccountBundle = serde_json::from_str(json.trim_start_matches('\u{feff}'))
        .map_err(|_| "Invalid account JSON")?;
    if bundle.format != "nro-accounts" || bundle.version != 1 {
        return Err("Unsupported account JSON format/version".into());
    }
    if bundle.accounts.len() > 1000 || bundle.presets.len() > 256 || bundle.servers.len() > 256 {
        return Err("Import limit: 1000 accounts, 256 presets/servers".into());
    }
    let mut next = accounts.clone();
    let mut next_presets = presets.clone();
    for (key, endpoint) in bundle.servers {
        if !valid_key(&key)
            || endpoint.host.trim().is_empty()
            || endpoint.host.len() > 253
            || endpoint.host.chars().any(char::is_whitespace)
            || endpoint.port == 0
        {
            return Err("Invalid server definition".into());
        }
        next.servers.insert(key, endpoint);
    }
    let mut report = ImportReport {
        added: 0,
        updated: 0,
        presets: bundle.presets.len(),
    };
    for (key, preset) in bundle.presets {
        if !valid_key(&key) || preset.label.trim().is_empty() || preset.label.len() > 200 {
            return Err("Invalid preset definition".into());
        }
        next_presets.presets.insert(key, preset);
    }
    let mut ids = BTreeSet::new();
    for account in bundle.accounts {
        if !valid_key(&account.id) || !ids.insert(account.id.clone()) {
            return Err("Invalid or duplicate account ID in JSON".into());
        }
        if account.username.trim().is_empty()
            || account.username.len() > 200
            || account.password.is_empty()
            || account.password.len() > 256
            || !next.servers.contains_key(&account.server)
            || !next_presets.presets.contains_key(&account.preset)
        {
            return Err("Invalid account, password, server or preset reference".into());
        }
        if let Some(old) = next.accounts.iter_mut().find(|a| a.id == account.id) {
            *old = account;
            report.updated += 1;
        } else {
            next.accounts.push(account);
            report.added += 1;
        }
    }
    if next.accounts.len() > 1000 {
        return Err("Dashboard limit: 1000 accounts".into());
    }
    Ok((next, next_presets, report, ids.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(id: &str) -> AccountConfig {
        AccountConfig {
            id: id.into(),
            server: "PROJ1".into(),
            username: "synthetic".into(),
            password: "synthetic-fixture-only".into(),
            preset: "default_farm".into(),
            auto_connect: true,
            overrides: None,
        }
    }
    #[test]
    fn roundtrip_password_presets_overrides_and_update_by_id() {
        let mut source = AccountsFile::default();
        source.accounts.push(fixture("a"));
        source.accounts.push(fixture("b"));
        source.accounts[0].overrides = Some(Default::default());
        let mut presets = PresetsFile::default();
        presets
            .presets
            .get_mut("default_farm")
            .unwrap()
            .settings
            .reconnect_wait_minutes = 7;
        let bundle = export(&source, &presets, &["a".into()]).unwrap();
        assert_eq!(bundle.accounts.len(), 1);
        let mut target = AccountsFile::default();
        target.accounts.push(fixture("a"));
        target.accounts[0].username = "old".into();
        let (next, loaded, report, ids) = prepare_import(
            &serde_json::to_string(&bundle).unwrap(),
            &target,
            &PresetsFile::default(),
        )
        .unwrap();
        assert_eq!(report.updated, 1);
        assert_eq!(report.added, 0);
        assert_eq!(ids, ["a"]);
        assert_eq!(next.accounts[0], source.accounts[0]);
        assert_eq!(loaded, presets);
    }
    #[test]
    fn invalid_batch_is_rejected_without_partial_change_or_secret_echo() {
        let mut accounts = AccountsFile::default();
        accounts.accounts.push(fixture("a"));
        let presets = PresetsFile::default();
        let mut bundle = export(&accounts, &presets, &[]).unwrap();
        bundle.accounts.push(fixture("a"));
        assert!(prepare_import(
            &serde_json::to_string(&bundle).unwrap(),
            &accounts,
            &presets
        )
        .is_err());
        bundle.accounts[1].id = "b".into();
        bundle.accounts[1].server = "missing".into();
        assert!(prepare_import(
            &serde_json::to_string(&bundle).unwrap(),
            &accounts,
            &presets
        )
        .is_err());
        assert_eq!(accounts.accounts.len(), 1);
        assert!(!prepare_import("{synthetic-password", &accounts, &presets)
            .err()
            .unwrap()
            .contains("synthetic-password"));
        bundle.accounts.clear();
        bundle.version = 9;
        assert!(prepare_import(
            &serde_json::to_string(&bundle).unwrap(),
            &accounts,
            &presets
        )
        .is_err());
        assert!(export(&accounts, &presets, &["unknown".into()]).is_err());
    }
}
