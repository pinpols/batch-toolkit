//! 使用操作系统原生钥匙串（macOS Keychain / Windows 凭据管理器 / Linux Secret Service）
//! 安全保存 OtterFlow 平台连接密码，本地零明文落盘。

use super::normalize_base_url;

const KEYRING_SERVICE: &str = "io.otterflow.ottok.platform";
const TRUSTED_DEVICE_SERVICE: &str = "io.otterflow.ottok.trusted_device";

fn credential_account_key(raw_base_url: &str, username: &str) -> Result<String, String> {
    let base_url = normalize_base_url(raw_base_url)?;
    let user = username.trim();
    if user.is_empty() {
        return Err("账号不能为空".to_string());
    }
    Ok(format!("{base_url}|{user}"))
}

pub fn save_password(raw_base_url: &str, username: &str, password: &str) -> Result<(), String> {
    if password.is_empty() {
        return Ok(());
    }
    let account = credential_account_key(raw_base_url, username)?;
    let entry = keyring::Entry::new(KEYRING_SERVICE, &account)
        .map_err(|e| format!("初始化系统钥匙串失败: {e}"))?;
    entry
        .set_password(password)
        .map_err(|e| format!("写入系统钥匙串失败: {e}"))
}

pub fn load_password(raw_base_url: &str, username: &str) -> Result<Option<String>, String> {
    let account = match credential_account_key(raw_base_url, username) {
        Ok(k) => k,
        Err(_) => return Ok(None),
    };
    let entry = keyring::Entry::new(KEYRING_SERVICE, &account)
        .map_err(|e| format!("初始化系统钥匙串失败: {e}"))?;
    match entry.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("读取系统钥匙串失败: {e}")),
    }
}

pub fn delete_password(raw_base_url: &str, username: &str) -> Result<(), String> {
    let account = match credential_account_key(raw_base_url, username) {
        Ok(k) => k,
        Err(_) => return Ok(()),
    };
    let entry = keyring::Entry::new(KEYRING_SERVICE, &account)
        .map_err(|e| format!("初始化系统钥匙串失败: {e}"))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("清除系统钥匙串失败: {e}")),
    }
}

fn trusted_device_account_key(raw_base_url: &str, username: &str) -> Result<String, String> {
    let base_url = normalize_base_url(raw_base_url)?;
    let user = username.trim().to_ascii_lowercase();
    if user.is_empty() {
        return Err("账号不能为空".to_string());
    }
    Ok(format!("{base_url}|{user}"))
}

pub fn save_trusted_device(raw_base_url: &str, username: &str, token: &str) -> Result<(), String> {
    if token.trim().is_empty() {
        return Ok(());
    }
    let account = trusted_device_account_key(raw_base_url, username)?;
    let entry = keyring::Entry::new(TRUSTED_DEVICE_SERVICE, &account)
        .map_err(|e| format!("初始化可信设备钥匙串失败: {e}"))?;
    entry
        .set_password(token.trim())
        .map_err(|e| format!("写入可信设备令牌失败: {e}"))
}

pub fn load_trusted_device(raw_base_url: &str, username: &str) -> Result<Option<String>, String> {
    let account = match trusted_device_account_key(raw_base_url, username) {
        Ok(k) => k,
        Err(_) => return Ok(None),
    };
    let entry = keyring::Entry::new(TRUSTED_DEVICE_SERVICE, &account)
        .map_err(|e| format!("初始化可信设备钥匙串失败: {e}"))?;
    match entry.get_password() {
        Ok(token) if !token.trim().is_empty() => Ok(Some(token)),
        Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("读取可信设备令牌失败: {e}")),
    }
}

pub fn delete_trusted_device(raw_base_url: &str, username: &str) -> Result<(), String> {
    let account = match trusted_device_account_key(raw_base_url, username) {
        Ok(k) => k,
        Err(_) => return Ok(()),
    };
    let entry = keyring::Entry::new(TRUSTED_DEVICE_SERVICE, &account)
        .map_err(|e| format!("初始化可信设备钥匙串失败: {e}"))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("清除可信设备令牌失败: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_credential_account_key() {
        assert_eq!(
            credential_account_key("http://localhost:18080/", " admin ").unwrap(),
            "http://localhost:18080|admin"
        );
        assert!(credential_account_key("http://localhost:18080", "   ").is_err());
        assert!(credential_account_key("ftp://invalid", "admin").is_err());
    }
}
