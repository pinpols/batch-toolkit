use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// 从 `ottok://<action>?server=...&channelCode=...&fileId=...&templateCode=...` 解析出的非敏感深链上下文。
/// 安全红线：绝不解析或接受密码、Cookie 或 Token 参数。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkPayload {
    pub action: String,
    pub server: Option<String>,
    pub channel_code: Option<String>,
    pub file_id: Option<i64>,
    pub template_code: Option<String>,
}

#[derive(Default)]
pub struct InitialDeepLink {
    payload: Mutex<Option<DeepLinkPayload>>,
}

impl InitialDeepLink {
    pub fn from_env_args() -> Self {
        let found = std::env::args()
            .skip(1)
            .find_map(|arg| parse_ottok_deep_link(&arg));
        Self {
            payload: Mutex::new(found),
        }
    }

    pub fn set(&self, payload: DeepLinkPayload) {
        if let Ok(mut slot) = self.payload.lock() {
            *slot = Some(payload);
        }
    }

    pub fn take(&self) -> Option<DeepLinkPayload> {
        self.payload.lock().ok().and_then(|mut slot| slot.take())
    }
}

/// 解析 `ottok://` 深链 URL，仅允许白名单动作（open / upload / errors / template）与安全参数。
pub fn parse_ottok_deep_link(raw: &str) -> Option<DeepLinkPayload> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("ottok://")
        .or_else(|| trimmed.strip_prefix("OTTOK://"))?;

    let (action_raw, query_raw) = match rest.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (rest, None),
    };
    let action_clean = action_raw.trim_matches('/').to_ascii_lowercase();
    let action = match action_clean.as_str() {
        "" | "open" => "open",
        "upload" => "upload",
        "errors" => "errors",
        "template" | "templates" => "template",
        _ => return None,
    }
    .to_string();

    let params = parse_query_params(query_raw.unwrap_or(""));
    let server = params
        .get("server")
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"));
    let channel_code = params
        .get("channelCode")
        .or_else(|| params.get("channel"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 128);
    let file_id = params
        .get("fileId")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|&v| v > 0);
    let template_code = params
        .get("templateCode")
        .or_else(|| params.get("template"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 128);

    Some(DeepLinkPayload {
        action,
        server,
        channel_code,
        file_id,
        template_code,
    })
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            let key = percent_decode(k);
            let val = percent_decode(v);
            if !key.is_empty() {
                map.insert(key, val);
            }
        }
    }
    map
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upload_and_errors_deep_links_safely() {
        let up = parse_ottok_deep_link(
            "ottok://upload?server=https%3A%2F%2Fbatch.internal%3A8443%2F&channelCode=SFTP_01",
        )
        .unwrap();
        assert_eq!(up.action, "upload");
        assert_eq!(up.server.as_deref(), Some("https://batch.internal:8443"));
        assert_eq!(up.channel_code.as_deref(), Some("SFTP_01"));

        let err = parse_ottok_deep_link("ottok://errors?server=http://localhost:8080&fileId=2048")
            .unwrap();
        assert_eq!(err.action, "errors");
        assert_eq!(err.file_id, Some(2048));

        let tpl = parse_ottok_deep_link(
            "ottok://template?server=http%3A%2F%2Flocalhost%3A18080&templateCode=TPL_ALPHA",
        )
        .unwrap();
        assert_eq!(tpl.action, "template");
        assert_eq!(tpl.server.as_deref(), Some("http://localhost:18080"));
        assert_eq!(tpl.template_code.as_deref(), Some("TPL_ALPHA"));
    }

    #[test]
    fn rejects_unknown_action_and_non_http_server() {
        assert!(parse_ottok_deep_link("ottok://evil?server=http://localhost:8080").is_none());
        let open = parse_ottok_deep_link("ottok://open?server=javascript:alert(1)").unwrap();
        assert!(open.server.is_none());
    }
}
