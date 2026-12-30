//! 登录载荷混合加密：对齐 `batch-console-api` 的 `ConsoleLoginKeyPairService`
//! （RSA-OAEP-SHA256 + MGF1-SHA256 包装随机 AES-256-GCM 密钥）。

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rand::RngCore;
use rand::rngs::OsRng;
use rsa::PublicKey;
use rsa::pkcs8::DecodePublicKey;
use rsa::sha2::Sha256;
use serde_json::{Value, json};

/// 使用服务端下发的 PEM 公钥加密 `{ username, password }`，输出 `{ encryptedKey, iv, ciphertext }`。
pub fn encrypt_login_payload(
    public_key_pem: &str,
    username: &str,
    password: &str,
) -> Result<Value, String> {
    let pub_key = PublicKey::from_public_key_pem(public_key_pem.trim())
        .map_err(|e| format!("解析平台登录公钥失败: {e}"))?;

    let mut aes_key = [0u8; 32];
    let mut iv = [0u8; 12];
    OsRng.fill_bytes(&mut aes_key);
    OsRng.fill_bytes(&mut iv);

    let plaintext = serde_json::to_vec(&json!({
        "username": username,
        "password": password,
    }))
    .map_err(|e| format!("序列化登录载荷失败: {e}"))?;

    let cipher =
        Aes256Gcm::new_from_slice(&aes_key).map_err(|e| format!("初始化 AES-256-GCM 失败: {e}"))?;
    let nonce = Nonce::from_slice(&iv);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_ref())
        .map_err(|e| format!("加密登录载荷失败: {e}"))?;

    let wrapped_key = pub_key
        .oaep_encrypt::<Sha256>(&aes_key)
        .map_err(|e| format!("RSA-OAEP 封装会话密钥失败: {e}"))?;

    Ok(json!({
        "encryptedKey": BASE64.encode(wrapped_key),
        "iv": BASE64.encode(iv),
        "ciphertext": BASE64.encode(ciphertext),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs8::EncodePublicKey;
    use rsa::{Generate, PrivateKey};
    use std::sync::OnceLock;

    fn test_keypair() -> &'static (PrivateKey, String) {
        static KEYPAIR: OnceLock<(PrivateKey, String)> = OnceLock::new();
        KEYPAIR.get_or_init(|| {
            let priv_key = PrivateKey::generate();
            let pub_pem = priv_key
                .to_public_key()
                .to_public_key_pem(rsa::pkcs8::LineEnding::LF)
                .unwrap();
            (priv_key, pub_pem)
        })
    }

    fn decrypt_login_payload(priv_key: &PrivateKey, payload: &Value) -> Value {
        let wrapped = BASE64
            .decode(payload["encryptedKey"].as_str().unwrap())
            .unwrap();
        let iv = BASE64.decode(payload["iv"].as_str().unwrap()).unwrap();
        let ct = BASE64
            .decode(payload["ciphertext"].as_str().unwrap())
            .unwrap();

        let aes_key = priv_key.oaep_decrypt::<Sha256>(&wrapped).unwrap();
        let cipher = Aes256Gcm::new_from_slice(&aes_key).unwrap();
        let plain = cipher.decrypt(Nonce::from_slice(&iv), ct.as_ref()).unwrap();
        serde_json::from_slice(&plain).unwrap()
    }

    #[test]
    fn hybrid_encrypts_and_roundtrips_with_rsa_oaep_sha256_and_aes_gcm() {
        let (priv_key, pub_pem) = test_keypair();

        let payload = encrypt_login_payload(pub_pem, "admin", "Secret#2026!").unwrap();
        let decoded = decrypt_login_payload(priv_key, &payload);
        assert_eq!(decoded["username"], "admin");
        assert_eq!(decoded["password"], "Secret#2026!");
    }

    #[test]
    fn encrypts_same_credentials_with_fresh_random_iv_and_wrapped_key() {
        let (priv_key, pub_pem) = test_keypair();

        let first = encrypt_login_payload(pub_pem, "operator", "Pass#1234").unwrap();
        let second = encrypt_login_payload(pub_pem, "operator", "Pass#1234").unwrap();

        assert_ne!(first["iv"], second["iv"]);
        assert_ne!(first["encryptedKey"], second["encryptedKey"]);
        assert_ne!(first["ciphertext"], second["ciphertext"]);
        assert_eq!(
            decrypt_login_payload(priv_key, &first),
            decrypt_login_payload(priv_key, &second)
        );
    }

    #[test]
    fn rejects_invalid_public_key_pem() {
        let err = encrypt_login_payload("not-a-valid-pem", "admin", "Secret#2026!").unwrap_err();
        assert!(
            err.contains("解析平台登录公钥失败"),
            "unexpected error: {err}"
        );
    }
}
