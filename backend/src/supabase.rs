use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::Utc;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const DEFAULT_TABLE: &str = "nro_vault";
const DEFAULT_ID: &str = "default";

#[derive(Clone, Debug)]
pub struct SupabaseConfig {
    pub url: String,
    pub service_role_key: String,
    pub table: String,
    pub vault_id: String,
}

#[derive(Deserialize)]
struct VaultRow {
    payload: String,
}

#[derive(Serialize)]
struct VaultWriteRow<'a> {
    id: &'a str,
    payload: &'a str,
    updated_at: String,
}

fn valid_table_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn valid_vault_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn validate_supabase_url(raw: &str) -> Result<String, String> {
    let parsed = url::Url::parse(raw.trim()).map_err(|_| "SUPABASE_URL không hợp lệ")?;
    let local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && local) {
        return Err("SUPABASE_URL phải dùng HTTPS (HTTP chỉ cho phép localhost khi test)".into());
    }
    if parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("SUPABASE_URL chỉ gồm giao thức, tên miền và cổng (không kèm path/query)".into());
    }
    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

pub fn config_from_env(
    mut read: impl FnMut(&str) -> Result<Option<String>, String>,
) -> Result<Option<SupabaseConfig>, String> {
    let url = read("SUPABASE_URL")?.filter(|v| !v.trim().is_empty());
    let key = read("SUPABASE_SERVICE_ROLE_KEY")?.filter(|v| !v.trim().is_empty());
    match (url, key) {
        (None, None) => Ok(None),
        (Some(_), None) | (None, Some(_)) => {
            Err("Cần đặt đồng thời cả SUPABASE_URL và SUPABASE_SERVICE_ROLE_KEY".into())
        }
        (Some(url), Some(service_role_key)) => {
            let url = validate_supabase_url(&url)?;
            let service_role_key = service_role_key.trim().to_string();
            if service_role_key.len() < 20 || service_role_key.chars().any(char::is_whitespace) {
                return Err("SUPABASE_SERVICE_ROLE_KEY không hợp lệ".into());
            }
            let table = read("SUPABASE_VAULT_TABLE")?
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| DEFAULT_TABLE.to_string());
            if !valid_table_name(&table) {
                return Err("SUPABASE_VAULT_TABLE chỉ gồm chữ cái ASCII, số và gạch dưới".into());
            }
            let vault_id = read("SUPABASE_VAULT_ID")?
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| DEFAULT_ID.to_string());
            if !valid_vault_id(&vault_id) {
                return Err("SUPABASE_VAULT_ID chỉ gồm chữ cái ASCII, số và - _ .".into());
            }
            Ok(Some(SupabaseConfig {
                url,
                service_role_key,
                table,
                vault_id,
            }))
        }
    }
}

pub fn key_from_env(
    mut read: impl FnMut(&str) -> Result<Option<String>, String>,
) -> Result<Option<[u8; 32]>, String> {
    let hex_val = read("NRO_KEY_HEX")?.filter(|v| !v.trim().is_empty());
    let b64_val = read("NRO_KEY_BASE64")?.filter(|v| !v.trim().is_empty());
    match (hex_val, b64_val) {
        (Some(_), Some(_)) => {
            Err("Chỉ đặt một trong hai biến NRO_KEY_HEX hoặc NRO_KEY_BASE64".into())
        }
        (None, None) => Ok(None),
        (Some(raw), None) => decode_hex_key(raw.trim()).map(Some),
        (None, Some(raw)) => decode_base64_key(raw.trim()).map(Some),
    }
}

pub fn decode_hex_key(raw: &str) -> Result<[u8; 32], String> {
    if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("NRO_KEY_HEX phải gồm đúng 64 ký tự hex (32 byte)".into());
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let pair = &raw[i * 2..i * 2 + 2];
        *slot = u8::from_str_radix(pair, 16)
            .map_err(|_| "NRO_KEY_HEX phải gồm đúng 64 ký tự hex (32 byte)".to_string())?;
    }
    Ok(out)
}

pub fn decode_base64_key(raw: &str) -> Result<[u8; 32], String> {
    let decoded = BASE64
        .decode(raw)
        .map_err(|_| "NRO_KEY_BASE64 phải giải mã ra đúng 32 byte".to_string())?;
    decoded
        .try_into()
        .map_err(|_| "NRO_KEY_BASE64 phải giải mã ra đúng 32 byte".to_string())
}

pub fn encode_hex_key(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[derive(Clone)]
pub struct SupabaseStore {
    client: Client,
    config: SupabaseConfig,
}

impl SupabaseStore {
    pub fn new(config: SupabaseConfig) -> Result<Self, String> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| "Không khởi tạo được HTTP client cho Supabase".to_string())?;
        Ok(Self { client, config })
    }

    pub fn description(&self) -> String {
        format!("{}/{}", self.config.table, self.config.vault_id)
    }

    fn endpoint(&self) -> String {
        format!("{}/rest/v1/{}", self.config.url, self.config.table)
    }

    fn request(&self, method: reqwest::Method) -> reqwest::RequestBuilder {
        self.client
            .request(method, self.endpoint())
            .header("apikey", &self.config.service_role_key)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.service_role_key),
            )
    }

    fn status_error(action: &str, status: StatusCode) -> String {
        let hint = match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                "kiểm tra SUPABASE_SERVICE_ROLE_KEY"
            }
            StatusCode::NOT_FOUND => "kiểm tra bảng Supabase đã được tạo chưa (SUPABASE_VAULT_TABLE)",
            StatusCode::CONFLICT => "vault trên Supabase đã tồn tại",
            _ => "kiểm tra kết nối và cấu hình Supabase",
        };
        format!("Supabase {action} thất bại (HTTP {}): {hint}", status.as_u16())
    }

    pub async fn fetch_vault(&self) -> Result<Option<Vec<u8>>, String> {
        let response = self
            .request(reqwest::Method::GET)
            .query(&[
                ("id", format!("eq.{}", self.config.vault_id)),
                ("select", "payload".into()),
                ("limit", "1".into()),
            ])
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| "Không kết nối được tới Supabase để đọc vault".to_string())?;
        if !response.status().is_success() {
            return Err(Self::status_error("đọc vault", response.status()));
        }
        let rows: Vec<VaultRow> = response
            .json()
            .await
            .map_err(|_| "Phản hồi vault từ Supabase không hợp lệ".to_string())?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(None);
        };
        let bytes = BASE64
            .decode(row.payload.trim())
            .map_err(|_| "Dữ liệu vault trên Supabase không phải Base64 hợp lệ".to_string())?;
        Ok(Some(bytes))
    }

    async fn write_vault(
        &self,
        encrypted_bytes: &[u8],
        upsert: bool,
        action: &str,
    ) -> Result<(), String> {
        let payload = BASE64.encode(encrypted_bytes);
        let body = VaultWriteRow {
            id: &self.config.vault_id,
            payload: &payload,
            updated_at: Utc::now().to_rfc3339(),
        };
        let mut req = self.request(reqwest::Method::POST);
        if upsert {
            req = req
                .query(&[("on_conflict", "id")])
                .header("Prefer", "resolution=merge-duplicates,return=minimal");
        } else {
            req = req.header("Prefer", "return=minimal");
        }
        let response = req
            .json(&body)
            .send()
            .await
            .map_err(|_| format!("Không kết nối được tới Supabase để {action}"))?;
        if !response.status().is_success() {
            return Err(Self::status_error(action, response.status()));
        }
        Ok(())
    }

    pub async fn insert_vault(&self, encrypted_bytes: &[u8]) -> Result<(), String> {
        self.write_vault(encrypted_bytes, false, "tạo vault").await
    }

    pub async fn upsert_vault(&self, encrypted_bytes: &[u8]) -> Result<(), String> {
        self.write_vault(encrypted_bytes, true, "lưu vault").await
    }

    pub async fn touch(&self) -> Result<(), String> {
        let response = self
            .request(reqwest::Method::GET)
            .query(&[
                ("id", format!("eq.{}", self.config.vault_id)),
                ("select", "id".into()),
                ("limit", "1".into()),
            ])
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| "Không ping được Supabase".to_string())?;
        if !response.status().is_success() {
            return Err(Self::status_error("ping giữ kết nối", response.status()));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "supabase_tests.rs"]
mod tests;
