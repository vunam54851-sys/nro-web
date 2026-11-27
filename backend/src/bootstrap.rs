use crate::{auth, store::Owner};

/// Called lazily only for a missing vault. Never inspect bootstrap credentials
/// during restart of an initialized installation.
pub fn owner_from_env(
    mut read: impl FnMut(&str) -> Result<Option<String>, String>,
) -> Result<Owner, String> {
    let username = read("NRO_ADMIN_USERNAME")?.unwrap_or_else(|| "admin".into());
    auth::validate_username(&username)?;
    let password = read("NRO_ADMIN_PASSWORD")?.ok_or("Lần chạy đầu cần NRO_ADMIN_PASSWORD (12–256 ký tự), hoặc chạy lệnh setup; không truyền mật khẩu qua dòng lệnh")?;
    let password_hash = auth::password_hash(&password)?;
    Ok(Owner {
        username,
        password_hash,
    })
}

pub fn read_env(name: &str) -> Result<Option<String>, String> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(_) => Err(format!("{name} phải là văn bản UTF-8 hợp lệ")),
    }
}

#[cfg(test)]
#[path = "bootstrap_tests.rs"]
mod tests;
