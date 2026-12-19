#[cfg(feature = "supabase")]
use crate::supabase::{SupabaseConfig, SupabaseStore};
use aes_gcm::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use nro_autos::AutoKind;
use nro_core::{AccountsFile, AppConfigStore, AutoRestartPolicy, PresetsFile};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Owner {
    pub username: String,
    pub password_hash: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AutoRestartIntent {
    pub kind: AutoKind,
    pub policy: AutoRestartPolicy,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Stored {
    pub owner: Owner,
    pub accounts: AccountsFile,
    pub presets: PresetsFile,
    #[serde(default)]
    pub trade_config: Option<nro_core::TradeQueueConfig>,
    #[serde(default)]
    pub trade_checkpoint: Option<nro_core::TradeCheckpoint>,
    #[serde(default)]
    pub bootstrap_config: Option<nro_core::AccBootstrapConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) auto_restart_intents: BTreeMap<String, AutoRestartIntent>,
}

impl Stored {
    pub(crate) fn auto_restart_policy(
        &self,
        id: &str,
        kind: AutoKind,
    ) -> Option<AutoRestartPolicy> {
        let account = self
            .accounts
            .accounts
            .iter()
            .find(|account| account.id == id)?;
        Some(nro_core::restart_policy(
            &self.core().effective_settings(account),
            kind,
        ))
    }

    /// Never downgrade a previously accepted Review intent after settings edits.
    pub(crate) fn promote_auto_restart_policies(&mut self) {
        if self.auto_restart_intents.is_empty() {
            return;
        }
        let core = self.core();
        for account in &self.accounts.accounts {
            if let Some(intent) = self.auto_restart_intents.get_mut(&account.id) {
                if nro_core::restart_policy(&core.effective_settings(account), intent.kind)
                    == AutoRestartPolicy::Review
                {
                    intent.policy = AutoRestartPolicy::Review;
                }
            }
        }
    }

    pub fn core(&self) -> AppConfigStore {
        // Core only resolves settings/endpoints. All web persistence goes
        // through Vault; never call the desktop plaintext save() here.
        AppConfigStore {
            config_dir: PathBuf::from("unused-web-store"),
            accounts_file: self.accounts.clone(),
            presets_file: self.presets.clone(),
        }
    }
}

enum VaultBackend {
    Local {
        path: PathBuf,
    },
    #[cfg(feature = "supabase")]
    Supabase(SupabaseStore),
}

pub struct Vault {
    data_dir: PathBuf,
    backend: VaultBackend,
    cipher: Aes256Gcm,
}

pub struct BootstrapReport {
    pub key_created: bool,
    pub admin_created: bool,
}

fn exists(path: &Path) -> Result<bool, String> {
    path.try_exists().map_err(|_| {
        "Không kiểm tra được kho dữ liệu/khóa; kiểm tra đường dẫn và quyền volume".into()
    })
}

fn private_file(path: &Path, data: &[u8], exclusive: bool) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true);
    if exclusive {
        options.create_new(true);
    } else {
        options.create(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "Không thể tạo tệp lưu trữ riêng".to_string())?;
    file.write_all(data)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Không thể ghi dữ liệu".to_string())
}

impl Vault {
    pub fn bootstrap(
        data_dir: &Path,
        key_path: &Path,
        owner: impl FnOnce() -> Result<Owner, String>,
    ) -> Result<(Self, Stored, BootstrapReport), String> {
        if exists(&data_dir.join("dashboard.vault"))? {
            // A missing/wrong key or a damaged vault is not a fresh install.
            // Fail closed without touching existing data or consulting env.
            let vault = Self::open(data_dir, key_path)?;
            let stored = vault.load()?;
            return Ok((
                vault,
                stored,
                BootstrapReport {
                    key_created: false,
                    admin_created: false,
                },
            ));
        }
        let owner = owner()?;
        let (vault, stored, key_created) = Self::create(data_dir, key_path, owner)?;
        Ok((
            vault,
            stored,
            BootstrapReport {
                key_created,
                admin_created: true,
            },
        ))
    }

    pub fn initialize(data_dir: &Path, key_path: &Path, owner: Owner) -> Result<(), String> {
        Self::create(data_dir, key_path, owner).map(|_| ())
    }

    fn create(
        data_dir: &Path,
        key_path: &Path,
        owner: Owner,
    ) -> Result<(Self, Stored, bool), String> {
        let path = data_dir.join("dashboard.vault");
        if exists(&path)? {
            return Err("Dashboard đã được thiết lập; không ghi đè dữ liệu hiện có".into());
        }
        fs::create_dir_all(data_dir)
            .map_err(|_| "Không thể tạo NRO_DATA_DIR; kiểm tra quyền ghi volume")?;
        if let Some(parent) = key_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .map_err(|_| "Không thể tạo thư mục NRO_KEY_FILE; kiểm tra quyền ghi volume")?;
        }
        let key_created = !exists(key_path)?;
        if key_created {
            private_file(key_path, &Aes256Gcm::generate_key(OsRng), true)?;
        }
        let path = data_dir.join("dashboard.vault");
        let vault = Self::open(data_dir, key_path)?;
        let stored = Stored {
            owner,
            accounts: AccountsFile::default(),
            presets: PresetsFile::default(),
            trade_config: None,
            trade_checkpoint: None,
            bootstrap_config: None,
            auto_restart_intents: BTreeMap::new(),
        };
        // Exclusive creation also prevents a concurrent setup from replacing
        // an owner initialized between the existence check and this write.
        private_file(&path, &vault.seal(&stored)?, true)?;
        Ok((vault, stored, key_created))
    }

    #[cfg(feature = "supabase")]
    pub async fn bootstrap_supabase(
        data_dir: PathBuf,
        config: SupabaseConfig,
        key: [u8; 32],
        owner: impl FnOnce() -> Result<Owner, String>,
    ) -> Result<(Self, Stored, BootstrapReport), String> {
        let store = SupabaseStore::new(config)?;
        let cipher =
            Aes256Gcm::new_from_slice(&key).map_err(|_| "Khóa dữ liệu không hợp lệ".to_string())?;
        let vault = Self {
            data_dir,
            backend: VaultBackend::Supabase(store.clone()),
            cipher,
        };
        if let Some(bytes) = store.fetch_vault().await? {
            let stored = vault.unseal(&bytes)?;
            return Ok((
                vault,
                stored,
                BootstrapReport {
                    key_created: false,
                    admin_created: false,
                },
            ));
        }
        let owner = owner()?;
        let stored = Stored {
            owner,
            accounts: AccountsFile::default(),
            presets: PresetsFile::default(),
            trade_config: None,
            trade_checkpoint: None,
            bootstrap_config: None,
            auto_restart_intents: BTreeMap::new(),
        };
        let bytes = vault.seal(&stored)?;
        store.insert_vault(&bytes).await?;
        Ok((
            vault,
            stored,
            BootstrapReport {
                key_created: false,
                admin_created: true,
            },
        ))
    }

    pub fn open(data_dir: &Path, key_path: &Path) -> Result<Self, String> {
        let key = fs::read(key_path).map_err(|_| "Không đọc được NRO_KEY_FILE; kiểm tra đường dẫn/quyền truy cập. Nếu vault đã tồn tại, cần khôi phục khóa gốc")?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "Khóa dữ liệu không hợp lệ")?;
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            backend: VaultBackend::Local {
                path: data_dir.join("dashboard.vault"),
            },
            cipher,
        })
    }

    pub fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }

    pub fn supabase_description(&self) -> Option<String> {
        match &self.backend {
            VaultBackend::Local { .. } => None,
            #[cfg(feature = "supabase")]
            VaultBackend::Supabase(store) => Some(store.description()),
        }
    }

    pub async fn touch_supabase(&self) -> Result<(), String> {
        match &self.backend {
            VaultBackend::Local { .. } => Ok(()),
            #[cfg(feature = "supabase")]
            VaultBackend::Supabase(store) => store.touch().await,
        }
    }

    fn unseal(&self, bytes: &[u8]) -> Result<Stored, String> {
        if bytes.len() < 37 || &bytes[..9] != b"NROVAULT1" {
            return Err("Tệp dữ liệu không hợp lệ".into());
        }
        let nonce = Nonce::from_slice(&bytes[9..21]);
        let plain = self
            .cipher
            .decrypt(
                nonce,
                aes_gcm::aead::Payload {
                    msg: &bytes[21..],
                    aad: b"NroWeb/v1",
                },
            )
            .map_err(|_| {
                "Không giải mã được dữ liệu; hãy kiểm tra khóa, không tạo dữ liệu thay thế"
            })?;
        serde_json::from_slice(&plain).map_err(|_| "Cấu trúc dữ liệu không hợp lệ".into())
    }

    pub fn load(&self) -> Result<Stored, String> {
        let path = match &self.backend {
            VaultBackend::Local { path } => path,
            #[cfg(feature = "supabase")]
            VaultBackend::Supabase(_) => return Err("Vault Supabase cần đọc bất đồng bộ".into()),
        };
        let bytes =
            fs::read(path).map_err(|_| "Chưa thiết lập dashboard hoặc không đọc được dữ liệu")?;
        self.unseal(&bytes)
    }

    #[cfg(all(test, feature = "supabase"))]
    pub async fn load_async(&self) -> Result<Stored, String> {
        match &self.backend {
            VaultBackend::Local { path } => {
                let bytes = fs::read(path)
                    .map_err(|_| "Chưa thiết lập dashboard hoặc không đọc được dữ liệu")?;
                self.unseal(&bytes)
            }
            #[cfg(feature = "supabase")]
            VaultBackend::Supabase(store) => {
                let bytes = store
                    .fetch_vault()
                    .await?
                    .ok_or("Chưa thiết lập vault trên Supabase")?;
                self.unseal(&bytes)
            }
        }
    }

    fn seal(&self, state: &Stored) -> Result<Vec<u8>, String> {
        let plain = serde_json::to_vec(state).map_err(|_| "Không thể chuẩn bị dữ liệu")?;
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let sealed = self
            .cipher
            .encrypt(
                &nonce,
                aes_gcm::aead::Payload {
                    msg: &plain,
                    aad: b"NroWeb/v1",
                },
            )
            .map_err(|_| "Không thể mã hóa dữ liệu")?;
        let mut bytes = b"NROVAULT1".to_vec();
        bytes.extend_from_slice(&nonce);
        bytes.extend_from_slice(&sealed);
        Ok(bytes)
    }

    fn save_local_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
        let suffix: String = bytes[9..21].iter().map(|b| format!("{b:02x}")).collect();
        let temp = path.with_extension(format!("{suffix}.tmp"));
        private_file(&temp, bytes, true)?;
        if fs::rename(&temp, path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err("Không thể lưu thay đổi; dữ liệu đang chạy được giữ nguyên".into());
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn save(&self, state: &Stored) -> Result<(), String> {
        let path = match &self.backend {
            VaultBackend::Local { path } => path,
            #[cfg(feature = "supabase")]
            VaultBackend::Supabase(_) => return Err("Vault Supabase cần lưu bất đồng bộ".into()),
        };
        let bytes = self.seal(state)?;
        Self::save_local_bytes(path, &bytes)
    }

    pub async fn save_async(&self, state: &Stored) -> Result<(), String> {
        let bytes = self.seal(state)?;
        match &self.backend {
            VaultBackend::Local { path } => Self::save_local_bytes(path, &bytes),
            #[cfg(feature = "supabase")]
            VaultBackend::Supabase(store) => store.upsert_vault(&bytes).await,
        }
    }
}
