//! Lưu/đọc cấu hình JSON cho Preset dùng chung (`config/presets.json`)
//! và danh sách tài khoản (`config/accounts.local.json`).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use nro_autos::ToolSettings;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEndpoint {
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountConfig {
    pub id: String,
    pub server: String,
    pub username: String,
    pub password: String,
    #[serde(default = "default_preset_name")]
    pub preset: String,
    #[serde(default)]
    pub auto_connect: bool,
    #[serde(default)]
    pub overrides: Option<ToolSettings>,
}

fn default_preset_name() -> String {
    "default_farm".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsFile {
    #[serde(default = "default_servers")]
    pub servers: BTreeMap<String, ServerEndpoint>,
    #[serde(default)]
    pub accounts: Vec<AccountConfig>,
}

impl Default for AccountsFile {
    fn default() -> Self {
        Self {
            servers: default_servers(),
            accounts: Vec::new(),
        }
    }
}

pub fn default_servers() -> BTreeMap<String, ServerEndpoint> {
    let mut map = BTreeMap::new();
    map.insert(
        "PROJ1".to_string(),
        ServerEndpoint {
            host: "103.74.103.235".to_string(),
            port: 14445,
        },
    );
    map.insert(
        "PROJ2".to_string(),
        ServerEndpoint {
            host: "103.74.103.235".to_string(),
            port: 14447,
        },
    );
    map.insert(
        "FARM".to_string(),
        ServerEndpoint {
            host: "farmnro.click".to_string(),
            port: 14445,
        },
    );
    map
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetConfig {
    pub label: String,
    #[serde(default)]
    pub settings: ToolSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetsFile {
    #[serde(default = "default_presets")]
    pub presets: BTreeMap<String, PresetConfig>,
}

impl Default for PresetsFile {
    fn default() -> Self {
        Self {
            presets: default_presets(),
        }
    }
}

pub fn default_presets() -> BTreeMap<String, PresetConfig> {
    let mut presets = BTreeMap::new();
    presets.insert(
        "default_farm".to_string(),
        PresetConfig {
            label: "Mặc định - Theo dõi & Dùng nhanh".to_string(),
            settings: ToolSettings::default(),
        },
    );
    presets
}

#[derive(Debug, Clone)]
pub struct AppConfigStore {
    pub config_dir: PathBuf,
    pub presets_file: PresetsFile,
    pub accounts_file: AccountsFile,
}

impl AppConfigStore {
    pub fn load_from_dir(config_dir: impl AsRef<Path>) -> Self {
        Self::try_load_from_dir(config_dir)
            .expect("Cannot load config; existing files were preserved")
    }

    pub fn try_load_from_dir(config_dir: impl AsRef<Path>) -> Result<Self, String> {
        let dir = config_dir.as_ref().to_path_buf();
        let presets_path = dir.join("presets.json");
        let accounts_path = dir.join("accounts.local.json");

        fn load<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
            match fs::read_to_string(path) {
                Ok(text) => serde_json::from_str(&text).map_err(|_| {
                    format!(
                        "Invalid config file {}; restore a backup before continuing",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    )
                }),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
                Err(_) => Err("Cannot read config directory; existing files were preserved".into()),
            }
        }
        let presets_file: PresetsFile = load(&presets_path)?;
        if presets_file.presets.is_empty() {
            return Err("Preset file is empty; existing files were preserved".into());
        }
        let mut accounts_file: AccountsFile = load(&accounts_path)?;

        for (k, v) in default_servers() {
            accounts_file.servers.entry(k).or_insert(v);
        }

        Ok(Self {
            config_dir: dir,
            presets_file,
            accounts_file,
        })
    }

    pub fn save(&self) -> Result<(), String> {
        fs::create_dir_all(&self.config_dir)
            .map_err(|e| format!("không thể tạo thư mục config: {e}"))?;

        let presets_json = serde_json::to_string_pretty(&self.presets_file)
            .map_err(|e| format!("lỗi serialize presets: {e}"))?;
        self.atomic_write("presets.json", presets_json.as_bytes())?;

        self.save_accounts_file(&self.accounts_file)
    }

    // Persist first so a failed write cannot remove a running account from memory.
    pub fn remove_accounts(&mut self, ids: &[String]) -> Result<usize, String> {
        let mut next = self.accounts_file.clone();
        next.accounts.retain(|account| !ids.contains(&account.id));
        let removed = self.accounts_file.accounts.len() - next.accounts.len();
        if removed != 0 {
            self.save_accounts_file(&next)?;
            self.accounts_file = next;
        }
        Ok(removed)
    }

    fn save_accounts_file(&self, accounts: &AccountsFile) -> Result<(), String> {
        fs::create_dir_all(&self.config_dir)
            .map_err(|e| format!("không thể tạo thư mục config: {e}"))?;
        let bytes = serde_json::to_vec_pretty(accounts).map_err(|_| "Cannot serialize accounts")?;
        self.atomic_write("accounts.local.json", &bytes)
    }

    fn atomic_write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        fs::create_dir_all(&self.config_dir).map_err(|e| e.to_string())?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp = self
            .config_dir
            .join(format!("{name}.{}.{stamp}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, self.config_dir.join(name))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result.map_err(|e| e.to_string())
    }

    pub fn save_preset(&mut self, key: String, preset: PresetConfig) -> Result<(), String> {
        let mut next = self.presets_file.clone();
        next.presets.insert(key, preset);
        let bytes = serde_json::to_vec_pretty(&next).map_err(|_| "Cannot serialize presets")?;
        self.atomic_write("presets.json", &bytes)?;
        self.presets_file = next;
        Ok(())
    }

    pub fn import_json(
        &mut self,
        json: &str,
    ) -> Result<(crate::account_transfer::ImportReport, Vec<String>), String> {
        let (accounts, presets, report, ids) =
            crate::account_transfer::prepare_import(json, &self.accounts_file, &self.presets_file)?;
        // Presets first: an interrupted import cannot leave accounts referring to missing presets.
        let bytes = serde_json::to_vec_pretty(&presets).map_err(|_| "Cannot serialize presets")?;
        let old_bytes = serde_json::to_vec_pretty(&self.presets_file)
            .map_err(|_| "Cannot serialize presets")?;
        self.atomic_write("presets.json", &bytes)?;
        if let Err(error) = self.save_accounts_file(&accounts) {
            self.atomic_write("presets.json", &old_bytes)
                .map_err(|_| "Import failed; preset rollback failed, inspect config storage")?;
            return Err(error);
        }
        self.presets_file = presets;
        self.accounts_file = accounts;
        Ok((report, ids))
    }

    pub fn effective_settings(&self, account: &AccountConfig) -> ToolSettings {
        if let Some(ov) = &account.overrides {
            return ov.clone();
        }
        self.presets_file
            .presets
            .get(&account.preset)
            .map(|p| p.settings.clone())
            .unwrap_or_default()
    }

    pub fn resolve_server(&self, server_name: &str) -> Option<ServerEndpoint> {
        self.accounts_file.servers.get(server_name).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_account_import_rolls_back_preset_file_and_keeps_workers_source_unchanged() {
        let mut store = scratch_store();
        store.save().unwrap();
        let before_accounts = store.accounts_file.clone();
        let before_presets = store.presets_file.clone();
        let preset_bytes = fs::read(store.config_dir.join("presets.json")).unwrap();
        let mut bundle = crate::account_transfer::export(&store.accounts_file, &store.presets_file, &[]).unwrap();
        bundle.presets.get_mut("default_farm").unwrap().settings.reconnect_wait_minutes = 17;
        fs::rename(store.config_dir.join("accounts.local.json"), store.config_dir.join("saved-accounts.json")).unwrap();
        fs::create_dir(store.config_dir.join("accounts.local.json")).unwrap();
        assert!(store.import_json(&serde_json::to_string(&bundle).unwrap()).is_err());
        assert_eq!(store.accounts_file, before_accounts);
        assert_eq!(store.presets_file, before_presets);
        assert_eq!(fs::read(store.config_dir.join("presets.json")).unwrap(), preset_bytes);
    }

    #[test]
    fn malformed_preset_is_never_silently_replaced_by_defaults() {
        let store = scratch_store();
        store.save().unwrap();
        let path = store.config_dir.join("presets.json");
        fs::write(&path, "invalid synthetic config").unwrap();
        assert!(AppConfigStore::try_load_from_dir(&store.config_dir).is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "invalid synthetic config"
        );
    }

    #[test]
    fn saved_preset_and_import_survive_reloads_and_failed_save_keeps_memory() {
        let mut store = scratch_store();
        store.save().unwrap();
        let mut preset = store.presets_file.presets["default_farm"].clone();
        preset.settings.reconnect_wait_minutes = 13;
        store
            .save_preset("default_farm".into(), preset.clone())
            .unwrap();
        let mut restored = AppConfigStore::load_from_dir(&store.config_dir);
        assert_eq!(restored.presets_file.presets["default_farm"], preset);
        let bundle =
            crate::account_transfer::export(&store.accounts_file, &store.presets_file, &[])
                .unwrap();
        restored
            .import_json(&serde_json::to_string(&bundle).unwrap())
            .unwrap();
        assert_eq!(
            AppConfigStore::load_from_dir(&store.config_dir).presets_file,
            store.presets_file
        );
        let before = restored.presets_file.clone();
        fs::rename(
            store.config_dir.join("presets.json"),
            store.config_dir.join("saved-presets.json"),
        )
        .unwrap();
        fs::create_dir(store.config_dir.join("presets.json")).unwrap();
        assert!(restored.save_preset("new".into(), preset).is_err());
        assert_eq!(restored.presets_file, before);
    }

    #[test]
    fn capsule_destination_defaults_and_preset_account_override_roundtrip() {
        let legacy: ToolSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.auto_mua_nhieu.destination.map_id, 5);
        assert_eq!(legacy.npc_menu_helper.destination.map_name, "Đảo Kamê");
        let mut store = scratch_store();
        let mut settings = legacy;
        settings.auto_mua_nhieu.destination.map_id = 24;
        settings.auto_mua_nhieu.destination.map_name = "Làng Aru".into();
        settings.auto_mua_nhieu.target_npc_id = Some(56);
        settings.npc_menu_helper.destination.map_id = 7;
        settings.npc_menu_helper.destination.map_name = "Làng Mori".into();
        store.presets_file.presets.insert(
            "travel".into(),
            PresetConfig {
                label: "Travel".into(),
                settings: settings.clone(),
            },
        );
        store.accounts_file.accounts[0].overrides = Some(settings.clone());
        store.save().unwrap();
        let loaded = AppConfigStore::load_from_dir(&store.config_dir);
        assert_eq!(loaded.presets_file.presets["travel"].settings, settings);
        assert_eq!(
            loaded.effective_settings(&loaded.accounts_file.accounts[0]),
            settings
        );
        fs::remove_file(store.config_dir.join("presets.json")).unwrap();
        fs::remove_file(store.config_dir.join("accounts.local.json")).unwrap();
        fs::remove_dir(store.config_dir).unwrap();
    }

    fn fake_account(id: &str) -> AccountConfig {
        AccountConfig {
            id: id.into(),
            server: "PROJ1".into(),
            username: "test_user".into(),
            password: "test_only".into(),
            preset: "default_farm".into(),
            auto_connect: false,
            overrides: None,
        }
    }

    fn scratch_store() -> AppConfigStore {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("delete-test-{}-{stamp}", std::process::id()));
        AppConfigStore {
            config_dir: dir,
            presets_file: PresetsFile::default(),
            accounts_file: AccountsFile {
                accounts: vec![fake_account("a"), fake_account("b")],
                ..AccountsFile::default()
            },
        }
    }

    #[test]
    fn reconnect_wait_defaults_for_legacy_config_and_persists_account_override_and_preset() {
        let legacy: ToolSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.reconnect_wait_minutes, 5);
        assert!(legacy.auto_recover_stuck_dead);
        let mut store = scratch_store();
        store
            .presets_file
            .presets
            .get_mut("default_farm")
            .unwrap()
            .settings
            .reconnect_wait_minutes = 2;
        let mut custom = ToolSettings::default();
        custom.reconnect_wait_minutes = 7;
        custom.auto_recover_stuck_dead = false;
        store.accounts_file.accounts[0].overrides = Some(custom);
        store.save().unwrap();
        let reloaded = AppConfigStore::load_from_dir(&store.config_dir);
        assert_eq!(
            reloaded
                .effective_settings(&reloaded.accounts_file.accounts[0])
                .reconnect_wait_minutes,
            7
        );
        assert_eq!(
            reloaded
                .effective_settings(&reloaded.accounts_file.accounts[1])
                .reconnect_wait_minutes,
            2
        );
        assert_eq!(reloaded.accounts_file, store.accounts_file);
        assert!(
            !reloaded
                .effective_settings(&reloaded.accounts_file.accounts[0])
                .auto_recover_stuck_dead
        );
        fs::remove_file(store.config_dir.join("presets.json")).unwrap();
        fs::remove_file(store.config_dir.join("accounts.local.json")).unwrap();
        fs::remove_dir(store.config_dir).unwrap();
    }

    #[test]
    fn delete_persists_single_bulk_and_empty_list_without_resurrecting_accounts() {
        let mut store = scratch_store();
        store.save().unwrap();
        let servers = store.accounts_file.servers.clone();
        let presets_before = fs::read(store.config_dir.join("presets.json")).unwrap();
        assert_eq!(store.remove_accounts(&["missing".into()]).unwrap(), 0);
        assert_eq!(store.remove_accounts(&["a".into(), "a".into()]).unwrap(), 1);
        let reloaded = AppConfigStore::load_from_dir(&store.config_dir);
        assert_eq!(reloaded.accounts_file.accounts.len(), 1);
        assert_eq!(reloaded.accounts_file.accounts[0].id, "b");
        assert_eq!(
            store
                .remove_accounts(&["b".into(), "missing".into()])
                .unwrap(),
            1
        );
        let reloaded = AppConfigStore::load_from_dir(&store.config_dir);
        assert!(reloaded.accounts_file.accounts.is_empty());
        assert_eq!(reloaded.accounts_file.servers, servers);
        assert_eq!(
            fs::read(store.config_dir.join("presets.json")).unwrap(),
            presets_before
        );
        assert_eq!(store.remove_accounts(&[]).unwrap(), 0);
        fs::remove_file(store.config_dir.join("presets.json")).unwrap();
        fs::remove_file(store.config_dir.join("accounts.local.json")).unwrap();
        fs::remove_dir(store.config_dir).unwrap();
    }

    #[test]
    fn delete_write_failure_keeps_memory_and_existing_data() {
        let mut store = scratch_store();
        fs::create_dir_all(&store.config_dir).unwrap();
        // A directory at the destination prevents the atomic replacement.
        let blocked = store.config_dir.join("accounts.local.json");
        fs::create_dir(&blocked).unwrap();
        let original = store.accounts_file.clone();
        assert!(store.remove_accounts(&["a".into()]).is_err());
        assert_eq!(store.accounts_file, original);
        assert_eq!(fs::read_dir(&store.config_dir).unwrap().count(), 1);
        assert!(blocked.is_dir());
        fs::remove_dir(blocked).unwrap();
        fs::remove_dir(store.config_dir).unwrap();
    }

    #[test]
    fn preset_override_precedence_works() {
        let mut store = AppConfigStore {
            config_dir: PathBuf::from("."),
            presets_file: PresetsFile::default(),
            accounts_file: AccountsFile::default(),
        };
        let mut custom = ToolSettings::default();
        custom.auto_dung_nhanh.delay_ms = 777;
        store.presets_file.presets.insert(
            "fast".to_string(),
            PresetConfig {
                label: "Nhanh".to_string(),
                settings: custom.clone(),
            },
        );

        let acc_preset = AccountConfig {
            id: "a1".into(),
            server: "PROJ1".into(),
            username: "u1".into(),
            password: "p1".into(),
            preset: "fast".into(),
            auto_connect: false,
            overrides: None,
        };
        assert_eq!(
            store
                .effective_settings(&acc_preset)
                .auto_dung_nhanh
                .delay_ms,
            777
        );

        let mut ov = ToolSettings::default();
        ov.auto_dung_nhanh.delay_ms = 123;
        let acc_override = AccountConfig {
            overrides: Some(ov),
            ..acc_preset
        };
        assert_eq!(
            store
                .effective_settings(&acc_override)
                .auto_dung_nhanh
                .delay_ms,
            123
        );
    }
}
