use aes_gcm::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use nro_core::{AccountsFile, AppConfigStore, PresetsFile};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Owner {
    pub username: String,
    pub password_hash: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Stored {
    pub owner: Owner,
    pub accounts: AccountsFile,
    pub presets: PresetsFile,
}

impl Stored {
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

pub struct Vault {
    path: PathBuf,
    cipher: Aes256Gcm,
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
    pub fn initialize(data_dir: &Path, key_path: &Path, owner: Owner) -> Result<(), String> {
        let path = data_dir.join("dashboard.vault");
        if path.exists() {
            return Err("Dashboard đã được thiết lập; không ghi đè dữ liệu hiện có".into());
        }
        fs::create_dir_all(data_dir).map_err(|_| "Không thể tạo thư mục dữ liệu")?;
        if let Some(parent) = key_path.parent() {
            fs::create_dir_all(parent).map_err(|_| "Không thể tạo thư mục khóa")?;
        }
        if !key_path.exists() {
            private_file(key_path, &Aes256Gcm::generate_key(OsRng), true)?;
        }
        let vault = Self::open(data_dir, key_path)?;
        vault.save(&Stored {
            owner,
            accounts: AccountsFile::default(),
            presets: PresetsFile::default(),
        })
    }

    pub fn open(data_dir: &Path, key_path: &Path) -> Result<Self, String> {
        let key = fs::read(key_path).map_err(|_| "Chưa có khóa dữ liệu. Chạy lệnh setup trước")?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "Khóa dữ liệu không hợp lệ")?;
        Ok(Self {
            path: data_dir.join("dashboard.vault"),
            cipher,
        })
    }

    pub fn load(&self) -> Result<Stored, String> {
        let bytes = fs::read(&self.path)
            .map_err(|_| "Chưa thiết lập dashboard hoặc không đọc được dữ liệu")?;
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

    pub fn save(&self, state: &Stored) -> Result<(), String> {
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
        let suffix: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
        let temp = self.path.with_extension(format!("{suffix}.tmp"));
        private_file(&temp, &bytes, true)?;
        if fs::rename(&temp, &self.path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err("Không thể lưu thay đổi; dữ liệu đang chạy được giữ nguyên".into());
        }
        Ok(())
    }
}
