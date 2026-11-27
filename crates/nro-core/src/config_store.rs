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
        let dir = config_dir.as_ref().to_path_buf();
        let presets_path = dir.join("presets.json");
        let accounts_path = dir.join("accounts.local.json");

        let presets_file = fs::read_to_string(&presets_path)
            .ok()
            .and_then(|s| serde_json::from_str::<PresetsFile>(&s).ok())
            .filter(|p| !p.presets.is_empty())
            .unwrap_or_default();

        let mut accounts_file = fs::read_to_string(&accounts_path)
            .ok()
            .and_then(|s| serde_json::from_str::<AccountsFile>(&s).ok())
            .unwrap_or_default();

        for (k, v) in default_servers() {
            accounts_file.servers.entry(k).or_insert(v);
        }

        Self {
            config_dir: dir,
            presets_file,
            accounts_file,
        }
    }

    pub fn save(&self) -> Result<(), String> {
        fs::create_dir_all(&self.config_dir)
            .map_err(|e| format!("không thể tạo thư mục config: {e}"))?;

        let presets_json = serde_json::to_string_pretty(&self.presets_file)
            .map_err(|e| format!("lỗi serialize presets: {e}"))?;
        fs::write(self.config_dir.join("presets.json"), presets_json)
            .map_err(|e| format!("không thể ghi presets.json: {e}"))?;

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
        let accounts_json = serde_json::to_vec_pretty(accounts)
            .map_err(|e| format!("lỗi serialize accounts: {e}"))?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp_path = self
            .config_dir
            .join(format!("accounts.local.{}.{stamp}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .map_err(|e| format!("không thể tạo file tạm accounts: {e}"))?;
        let result = (|| {
            file.write_all(&accounts_json)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp_path, self.config_dir.join("accounts.local.json"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        result.map_err(|e| format!("không thể ghi accounts.local.json: {e}"))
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
