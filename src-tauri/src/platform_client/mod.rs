pub mod credentials;
mod login_crypto;
mod transfer;

pub use transfer::convert_template_to_schema;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use batch_toolkit_core::TaskProgress;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 单分片大小：4 MiB（兼顾低内存与大文件传输吞吐，支持最高 10,000 片 ≈ 40 GB）。
const UPLOAD_CHUNK_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CHUNKS: u64 = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSessionStatus {
    pub connected: bool,
    pub base_url: Option<String>,
    pub username: Option<String>,
    pub tenant_id: Option<String>,
    pub authorities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformTenantSummary {
    pub tenant_id: String,
    pub tenant_name: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformFileTemplateSummary {
    pub id: i64,
    pub tenant_id: String,
    pub template_code: String,
    pub template_name: String,
    pub file_format_type: String,
    pub delimiter: String,
    pub charset: String,
    pub header_rows: i32,
    pub field_mappings: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformFileTemplatePage {
    pub items: Vec<PlatformFileTemplateSummary>,
    pub total: u64,
    pub page_no: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformUploadTarget {
    pub tenant_id: String,
    pub calendar_code: String,
    pub workflow_definition_id: i64,
    pub workflow_code: String,
    pub workflow_name: String,
    pub file_group_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformChannelSummary {
    pub id: i64,
    pub channel_code: String,
    pub channel_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformUploadRequest {
    pub file_path: String,
    pub channel_code: String,
    pub confirm_arrival: bool,
    pub resume_file_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformUploadReport {
    pub file_id: i64,
    pub file_name: String,
    pub total_bytes: u64,
    pub total_chunks: usize,
    pub skipped_chunks: usize,
    pub confirmed_arrival: bool,
    pub elapsed_ms: u64,
}

const TRUSTED_DEVICE_COOKIE_NAME: &str = "batch_console_trusted_device";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformLoginResult {
    pub auth_status: String,
    pub session: Option<PlatformSessionStatus>,
    pub challenge_id: Option<String>,
    pub username: Option<String>,
    pub tenant_id: Option<String>,
    pub must_change_password: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformErrorDownloadReport {
    pub file_id: i64,
    pub saved_path: String,
    pub bytes_written: u64,
}

struct ActiveSession {
    base_url: String,
    username: String,
    tenant_id: String,
    authorities: Vec<String>,
    client: Client,
}

struct PendingMfaChallenge {
    base_url: String,
    username: String,
    challenge_id: String,
    client: Client,
}

/// 可选的 OtterFlow 平台联动客户端（仅桌面端可用，默认未连接时不发起任何网络请求）。
/// `batch_console_token` HttpOnly Cookie 仅驻留内存 CookieJar，退出或断开即毁。
#[derive(Default, Clone)]
pub struct PlatformClientState {
    session: Arc<Mutex<Option<ActiveSession>>>,
    pending_mfa: Arc<Mutex<Option<PendingMfaChallenge>>>,
}

impl PlatformClientState {
    pub fn status(&self) -> PlatformSessionStatus {
        let Ok(guard) = self.session.lock() else {
            return offline_status();
        };
        match guard.as_ref() {
            Some(s) => PlatformSessionStatus {
                connected: true,
                base_url: Some(s.base_url.clone()),
                username: Some(s.username.clone()),
                tenant_id: Some(s.tenant_id.clone()),
                authorities: s.authorities.clone(),
            },
            None => offline_status(),
        }
    }

    pub fn login(
        &self,
        raw_base_url: &str,
        username: &str,
        password: &str,
    ) -> Result<PlatformLoginResult, String> {
        let base_url = normalize_base_url(raw_base_url)?;
        let trimmed_user = username.trim();
        let client = Client::builder()
            .cookie_store(true)
            .user_agent(desktop_user_agent())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))?;

        // 1. 探测服务端是否启用登录载荷加密（GET /public-key 返回 404 则走明文）
        let login_body = build_login_payload(&client, &base_url, trimmed_user, password)?;

        // 2. 若系统钥匙串中存有该账号的可信设备令牌，则在登录请求上附带对应 Cookie
        let login_url = format!("{base_url}/api/console/auth/login");
        let mut req = client.post(&login_url).json(&login_body);
        let sent_trusted_device = if let Ok(Some(device_token)) =
            credentials::load_trusted_device(&base_url, trimmed_user)
        {
            req = req.header(
                reqwest::header::COOKIE,
                format!("{TRUSTED_DEVICE_COOKIE_NAME}={device_token}"),
            );
            true
        } else {
            false
        };
        let resp = req
            .send()
            .map_err(|e| format_connect_error(&base_url, &e))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            return Err(format_login_error(status.as_u16(), &text, &base_url));
        }

        let login_json: Value = resp.json().map_err(|e| format!("解析登录响应失败: {e}"))?;
        let login_data = unwrap_data(&login_json)?.clone();
        let auth_status = login_data
            .get("authStatus")
            .and_then(Value::as_str)
            .unwrap_or("AUTHENTICATED");
        let must_change_password = login_data
            .get("mustChangePassword")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if auth_status.eq_ignore_ascii_case("MFA_REQUIRED") {
            // 若携带了旧可信设备令牌仍被要求 MFA，说明设备令牌已过期或被吊销，清理旧条目
            if sent_trusted_device {
                let _ = credentials::delete_trusted_device(&base_url, trimmed_user);
            }
            let challenge_id = login_data
                .get("challengeId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "平台要求 MFA 二步验证，但未返回有效的 challengeId".to_string())?
                .to_string();
            let resp_user = login_data
                .get("username")
                .and_then(Value::as_str)
                .unwrap_or(trimmed_user)
                .to_string();
            let resp_tenant = login_data
                .get("tenantId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let mut mfa_guard = self
                .pending_mfa
                .lock()
                .map_err(|_| "MFA 状态锁异常".to_string())?;
            *mfa_guard = Some(PendingMfaChallenge {
                base_url,
                username: resp_user.clone(),
                challenge_id: challenge_id.clone(),
                client,
            });
            return Ok(PlatformLoginResult {
                auth_status: "MFA_REQUIRED".to_string(),
                session: None,
                challenge_id: Some(challenge_id),
                username: Some(resp_user),
                tenant_id: resp_tenant,
                must_change_password,
            });
        }

        if !auth_status.eq_ignore_ascii_case("AUTHENTICATED") {
            return Err(format_non_authenticated_status(auth_status));
        }

        self.clear_pending_mfa();
        let status = self.finalize_authenticated_session(base_url, trimmed_user, client)?;
        Ok(PlatformLoginResult {
            auth_status: "AUTHENTICATED".to_string(),
            session: Some(status),
            challenge_id: None,
            username: None,
            tenant_id: None,
            must_change_password,
        })
    }

    /// 完成 TOTP 动态码 / 恢复码二步验证，按需将服务端签发的可信设备 Cookie 存入系统钥匙串。
    pub fn verify_mfa(
        &self,
        challenge_id: &str,
        code: &str,
        trust_device: bool,
    ) -> Result<PlatformLoginResult, String> {
        let trimmed_code = code.trim();
        if trimmed_code.len() < 6 || trimmed_code.len() > 32 {
            return Err("请输入 6 位动态验证码或一次性恢复码".to_string());
        }
        let pending = {
            let guard = self
                .pending_mfa
                .lock()
                .map_err(|_| "MFA 状态锁异常".to_string())?;
            let item = guard
                .as_ref()
                .ok_or_else(|| "二步验证会话已失效，请重新输入账号密码登录".to_string())?;
            if item.challenge_id != challenge_id.trim() {
                return Err("二步验证 challengeId 不匹配，请重新登录".to_string());
            }
            (
                item.base_url.clone(),
                item.username.clone(),
                item.challenge_id.clone(),
                item.client.clone(),
            )
        };
        let (base_url, username, cid, client) = pending;
        let verify_url = format!("{base_url}/api/console/auth/mfa/verify");
        let resp = client
            .post(&verify_url)
            .json(&serde_json::json!({
                "challengeId": cid,
                "code": trimmed_code,
                "trustDevice": trust_device,
                "deviceName": desktop_device_name(),
            }))
            .send()
            .map_err(|e| format_connect_error(&base_url, &e))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            return Err(format_login_error(status.as_u16(), &text, &base_url));
        }

        // 若用户勾选了「信任此设备」且后端下发了可信设备 Cookie，将其安全存入系统钥匙串；否则清理旧令牌
        if trust_device {
            if let Some(token) =
                extract_set_cookie_value(resp.headers(), TRUSTED_DEVICE_COOKIE_NAME)
            {
                let _ = credentials::save_trusted_device(&base_url, &username, &token);
            }
        } else {
            let _ = credentials::delete_trusted_device(&base_url, &username);
        }

        let verify_json: Value = resp
            .json()
            .map_err(|e| format!("解析二步验证响应失败: {e}"))?;
        let verify_data = unwrap_data(&verify_json)?.clone();
        let must_change_password = verify_data
            .get("mustChangePassword")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        self.clear_pending_mfa();
        let status = self.finalize_authenticated_session(base_url, &username, client)?;
        Ok(PlatformLoginResult {
            auth_status: "AUTHENTICATED".to_string(),
            session: Some(status),
            challenge_id: None,
            username: None,
            tenant_id: None,
            must_change_password,
        })
    }

    pub fn cancel_mfa(&self) {
        self.clear_pending_mfa();
    }

    fn clear_pending_mfa(&self) {
        if let Ok(mut guard) = self.pending_mfa.lock() {
            *guard = None;
        }
    }

    fn finalize_authenticated_session(
        &self,
        base_url: String,
        fallback_user: &str,
        client: Client,
    ) -> Result<PlatformSessionStatus, String> {
        let me_url = format!("{base_url}/api/console/auth/me");
        let me_resp = client
            .get(&me_url)
            .send()
            .map_err(|e| format!("获取当前用户信息失败: {e}"))?;
        if !me_resp.status().is_success() {
            return Err(format!("获取当前用户信息失败（HTTP {}）", me_resp.status()));
        }
        let me_json: Value = me_resp
            .json()
            .map_err(|e| format!("解析用户信息失败: {e}"))?;
        let data = unwrap_data(&me_json)?;
        let profile_user = data
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or(fallback_user)
            .to_string();
        let tenant_id = data
            .get("tenantId")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_string();
        let authorities: Vec<String> = data
            .get("authorities")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        let status = PlatformSessionStatus {
            connected: true,
            base_url: Some(base_url.clone()),
            username: Some(profile_user.clone()),
            tenant_id: Some(tenant_id.clone()),
            authorities: authorities.clone(),
        };

        let mut guard = self
            .session
            .lock()
            .map_err(|_| "会话状态锁异常".to_string())?;
        *guard = Some(ActiveSession {
            base_url,
            username: profile_user,
            tenant_id,
            authorities,
            client,
        });
        Ok(status)
    }

    pub fn logout(&self) -> Result<PlatformSessionStatus, String> {
        self.clear_pending_mfa();
        let taken = {
            let mut guard = self
                .session
                .lock()
                .map_err(|_| "会话状态锁异常".to_string())?;
            guard.take()
        };
        if let Some(session) = taken {
            let url = format!("{}/api/console/auth/logout", session.base_url);
            let _ = session.client.post(&url).send();
        }
        Ok(offline_status())
    }

    fn snapshot_session(&self) -> Result<(String, String, Client), String> {
        let guard = self
            .session
            .lock()
            .map_err(|_| "会话状态锁异常".to_string())?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "当前处于纯离线模式，请先在右上角连接 OtterFlow 平台".to_string())?;
        Ok((
            session.base_url.clone(),
            session.tenant_id.clone(),
            session.client.clone(),
        ))
    }

    pub fn list_file_templates(
        &self,
        keyword: Option<&str>,
        page_no: u32,
        page_size: u32,
    ) -> Result<PlatformFileTemplatePage, String> {
        let (base_url, tenant_id, client) = self.snapshot_session()?;
        let url = format!("{base_url}/api/console/file-templates");
        let safe_page = page_no.max(1);
        let safe_size = page_size.clamp(1, 100);
        let page_str = safe_page.to_string();
        let size_str = safe_size.to_string();
        let mut query: Vec<(&str, &str)> = vec![
            ("pageNo", page_str.as_str()),
            ("pageSize", size_str.as_str()),
        ];
        if !tenant_id.is_empty() {
            query.push(("tenantId", tenant_id.as_str()));
        }
        let kw = keyword.map(str::trim).unwrap_or_default();
        if !kw.is_empty() {
            query.push(("keyword", kw));
        }
        let resp = client
            .get(&url)
            .query(&query)
            .send()
            .map_err(|e| format!("拉取平台模板列表失败: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            return Err(extract_api_error(
                &text,
                &format!("拉取模板失败（HTTP {status}）"),
            ));
        }
        let body: Value = resp.json().map_err(|e| format!("解析模板响应失败: {e}"))?;
        let data = unwrap_data(&body)?;
        let items = data
            .get("records")
            .or_else(|| data.get("items"))
            .or_else(|| data.get("content"))
            .and_then(Value::as_array)
            .or_else(|| data.as_array())
            .cloned()
            .unwrap_or_default();

        let mut list = Vec::with_capacity(items.len());
        for item in items {
            let id = item.get("id").and_then(Value::as_i64).unwrap_or_default();
            let template_code = item
                .get("templateCode")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if template_code.is_empty() {
                continue;
            }
            list.push(PlatformFileTemplateSummary {
                id,
                tenant_id: item
                    .get("tenantId")
                    .and_then(Value::as_str)
                    .unwrap_or(&tenant_id)
                    .to_string(),
                template_code,
                template_name: item
                    .get("templateName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                file_format_type: item
                    .get("fileFormatType")
                    .and_then(Value::as_str)
                    .unwrap_or("DELIMITED")
                    .to_string(),
                delimiter: item
                    .get("delimiter")
                    .and_then(Value::as_str)
                    .unwrap_or(",")
                    .to_string(),
                charset: item
                    .get("charset")
                    .and_then(Value::as_str)
                    .unwrap_or("UTF-8")
                    .to_string(),
                header_rows: item.get("headerRows").and_then(Value::as_i64).unwrap_or(1) as i32,
                field_mappings: item
                    .get("fieldMappings")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                description: item
                    .get("description")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
            });
        }
        let total = data
            .get("total")
            .and_then(Value::as_u64)
            .unwrap_or(list.len() as u64);
        let resp_page_no = data
            .get("pageNo")
            .and_then(Value::as_u64)
            .map(|v| v as u32)
            .unwrap_or(safe_page);
        let resp_page_size = data
            .get("pageSize")
            .and_then(Value::as_u64)
            .map(|v| v as u32)
            .unwrap_or(safe_size);
        let has_more = data
            .get("hasMore")
            .and_then(Value::as_bool)
            .unwrap_or((u64::from(resp_page_no) * u64::from(resp_page_size)) < total);
        Ok(PlatformFileTemplatePage {
            items: list,
            total,
            page_no: resp_page_no,
            page_size: resp_page_size,
            has_more,
        })
    }

    pub fn list_upload_targets(
        &self,
    ) -> Result<(Vec<PlatformUploadTarget>, Vec<PlatformChannelSummary>), String> {
        let (base_url, tenant_id, client) = self.snapshot_session()?;
        let targets_url = format!("{base_url}/api/console/files/manual-upload-targets");
        let mut target_query: Vec<(&str, &str)> = Vec::new();
        if !tenant_id.is_empty() {
            target_query.push(("tenantId", tenant_id.as_str()));
        }
        let t_resp = client
            .get(&targets_url)
            .query(&target_query)
            .send()
            .map_err(|e| format!("拉取上传目标失败: {e}"))?;
        let mut targets = Vec::new();
        if t_resp.status().is_success() {
            if let Ok(body) = t_resp.json::<Value>() {
                if let Ok(data) = unwrap_data(&body) {
                    if let Some(arr) = data.as_array() {
                        for item in arr {
                            if let Ok(parsed) =
                                serde_json::from_value::<PlatformUploadTarget>(item.clone())
                            {
                                targets.push(parsed);
                            }
                        }
                    }
                }
            }
        }

        let channels_url = format!("{base_url}/api/console/file-channels");
        let mut channel_query: Vec<(&str, &str)> = vec![("pageNo", "1"), ("pageSize", "100")];
        if !tenant_id.is_empty() {
            channel_query.push(("tenantId", tenant_id.as_str()));
        }
        let c_resp = client
            .get(&channels_url)
            .query(&channel_query)
            .send()
            .map_err(|e| format!("拉取文件通道失败: {e}"))?;
        let mut channels = Vec::new();
        if c_resp.status().is_success() {
            if let Ok(body) = c_resp.json::<Value>() {
                if let Ok(data) = unwrap_data(&body) {
                    let arr = data
                        .get("records")
                        .or_else(|| data.get("items"))
                        .or_else(|| data.get("content"))
                        .and_then(Value::as_array)
                        .or_else(|| data.as_array());
                    if let Some(list) = arr {
                        for item in list {
                            let code = item
                                .get("channelCode")
                                .and_then(Value::as_str)
                                .unwrap_or_default();
                            if code.is_empty() {
                                continue;
                            }
                            channels.push(PlatformChannelSummary {
                                id: item.get("id").and_then(Value::as_i64).unwrap_or_default(),
                                channel_code: code.to_string(),
                                channel_name: item
                                    .get("channelName")
                                    .and_then(Value::as_str)
                                    .unwrap_or(code)
                                    .to_string(),
                            });
                        }
                    }
                }
            }
        }
        Ok((targets, channels))
    }

    pub fn list_tenants(&self) -> Result<Vec<PlatformTenantSummary>, String> {
        let (base_url, _, client) = self.snapshot_session()?;
        let url = format!("{base_url}/api/console/tenants");
        let resp = client
            .get(&url)
            .query(&[("pageNo", "1"), ("pageSize", "100")])
            .send()
            .map_err(|e| format!("拉取租户列表失败: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            return Err(extract_api_error(
                &text,
                &format!("拉取租户列表失败（HTTP {status}）"),
            ));
        }
        let body: Value = resp.json().map_err(|e| format!("解析租户响应失败: {e}"))?;
        let data = unwrap_data(&body)?;
        let items = data
            .get("records")
            .or_else(|| data.get("items"))
            .or_else(|| data.get("content"))
            .and_then(Value::as_array)
            .or_else(|| data.as_array())
            .cloned()
            .unwrap_or_default();
        let mut list = Vec::with_capacity(items.len());
        for item in items {
            let tid = item
                .get("tenantId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string();
            if tid.is_empty() {
                continue;
            }
            let name = item
                .get("tenantName")
                .and_then(Value::as_str)
                .unwrap_or(&tid)
                .to_string();
            let status = item
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("ACTIVE")
                .to_string();
            list.push(PlatformTenantSummary {
                tenant_id: tid,
                tenant_name: name,
                status,
            });
        }
        Ok(list)
    }

    pub fn switch_tenant(&self, target_tenant_id: &str) -> Result<PlatformSessionStatus, String> {
        let next_tid = target_tenant_id.trim();
        if next_tid.is_empty() {
            return Err("目标租户不能为空".to_string());
        }
        let mut guard = self
            .session
            .lock()
            .map_err(|_| "会话状态锁异常".to_string())?;
        let session = guard
            .as_mut()
            .ok_or_else(|| "当前未连接平台，无法切换租户".to_string())?;
        let can_switch = session
            .authorities
            .iter()
            .any(|r| r == "ROLE_ADMIN" || r == "ROLE_AUDITOR");
        if !can_switch {
            return Err("仅平台超管或平台审计角色支持跨租户切换".to_string());
        }
        session.tenant_id = next_tid.to_string();
        Ok(PlatformSessionStatus {
            connected: true,
            base_url: Some(session.base_url.clone()),
            username: Some(session.username.clone()),
            tenant_id: Some(session.tenant_id.clone()),
            authorities: session.authorities.clone(),
        })
    }
}

fn format_connect_error(base_url: &str, err: &reqwest::Error) -> String {
    if err.is_timeout() {
        format!("连接超时（{base_url}），请检查网络或服务响应")
    } else if err.is_connect() {
        format!("无法连接到后端服务（{base_url}），请确认服务已启动且地址/端口正确")
    } else {
        format!("网络请求失败（{base_url}），请检查地址或代理配置")
    }
}

fn offline_status() -> PlatformSessionStatus {
    PlatformSessionStatus {
        connected: false,
        base_url: None,
        username: None,
        tenant_id: None,
        authorities: Vec::new(),
    }
}

fn normalize_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("平台地址必须以 http:// 或 https:// 开头".to_string());
    }
    Ok(trimmed.to_string())
}

fn unwrap_data(json: &Value) -> Result<&Value, String> {
    if let Some(code) = json.get("code").and_then(Value::as_str) {
        if code != "0" && !code.eq_ignore_ascii_case("OK") && !code.eq_ignore_ascii_case("SUCCESS")
        {
            let msg = json
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("平台返回业务错误");
            return Err(format!("{msg} ({code})"));
        }
    }
    Ok(json.get("data").unwrap_or(json))
}

fn desktop_user_agent() -> String {
    format!("OttoK-Desktop/{}", std::env::consts::OS)
}

fn desktop_device_name() -> String {
    let os_label = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    format!("OttoK Desktop ({os_label})")
}

/// 探测 `/api/console/auth/public-key`：
/// - 服务端关闭加密（返回 404 或无公钥）→ 走明文 JSON；
/// - 服务端开启加密（返回 PEM 公钥）→ 使用 RSA-OAEP-SHA256 + AES-256-GCM 混合加密。
fn build_login_payload(
    client: &Client,
    base_url: &str,
    username: &str,
    password: &str,
) -> Result<Value, String> {
    let pub_key_url = format!("{base_url}/api/console/auth/public-key");
    if let Ok(resp) = client
        .get(&pub_key_url)
        .timeout(Duration::from_secs(5))
        .send()
    {
        if resp.status().is_success() {
            if let Ok(body) = resp.json::<Value>() {
                if let Ok(data) = unwrap_data(&body) {
                    if let Some(pem) = data
                        .get("publicKeyPem")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        return login_crypto::encrypt_login_payload(pem, username, password);
                    }
                }
            }
        }
    }
    Ok(serde_json::json!({
        "username": username,
        "password": password,
    }))
}

fn extract_set_cookie_value(
    headers: &reqwest::header::HeaderMap,
    cookie_name: &str,
) -> Option<String> {
    let prefix = format!("{cookie_name}=");
    for val in headers.get_all(reqwest::header::SET_COOKIE) {
        let Ok(raw) = val.to_str() else {
            continue;
        };
        let mut parts = raw.split(';');
        let first = parts.next()?.trim();
        let Some(token) = first.strip_prefix(&prefix) else {
            continue;
        };
        let is_cleared = parts.any(|p| p.trim().eq_ignore_ascii_case("max-age=0"));
        let trimmed = token.trim();
        if !is_cleared && !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn format_non_authenticated_status(auth_status: &str) -> String {
    match auth_status.to_ascii_uppercase().as_str() {
        "MFA_ENROLLMENT_REQUIRED" => {
            "平台安全策略要求该账号先绑定身份验证器（TOTP），请先在浏览器打开 OtterFlow 控制台完成初次绑定后再连接"
                .to_string()
        }
        "PASSWORD_CHANGE_REQUIRED" => {
            "该账号需先修改密码后方可登录，请先在浏览器打开 OtterFlow 控制台完成改密后再连接"
                .to_string()
        }
        "STEP_UP_REQUIRED" => {
            "当前会话需要完成高强度二次认证，请先在浏览器打开 OtterFlow 控制台完成验证后再连接"
                .to_string()
        }
        other => format!(
            "当前账号尚未完成平台认证（状态: {other}），请先在浏览器打开 OtterFlow 控制台完成验证后再连接"
        ),
    }
}

fn format_login_error(status_code: u16, body: &str, base_url: &str) -> String {
    if let Ok(json) = serde_json::from_str::<Value>(body) {
        let code = json.get("code").and_then(Value::as_str).unwrap_or_default();
        let msg = json
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if code.eq_ignore_ascii_case("CAPTCHA_REQUIRED")
            || msg.contains("captcha_required")
            || msg.contains("captcha_failed")
        {
            return "当前账号或网络触发了平台登录风控，请先在浏览器打开 OtterFlow 控制台完成一次登录验证后再连接，或 15 分钟后重试"
                .to_string();
        }
        if msg == "error.auth.invalid_credentials" {
            return "账号或密码错误，请核对后重试".to_string();
        }
        if msg == "error.auth.totp_code_replayed" {
            return "该动态验证码刚刚已被使用，请等待验证器刷新下一个 6 位码后重试".to_string();
        }
        if msg == "error.auth.totp_code_invalid"
            || msg.contains("mfa_code_invalid")
            || msg.contains("totp_invalid")
        {
            return "验证码或恢复码无效，请核对后重试".to_string();
        }
        if msg == "error.auth.mfa_challenge_expired"
            || msg.contains("challenge_expired")
            || msg.contains("challenge_invalid")
        {
            return "二步验证已过期，请返回重新输入账号密码".to_string();
        }
        if msg == "error.auth.totp_disabled" {
            return "当前平台已关闭 TOTP 验证功能，请返回重新登录".to_string();
        }
        if msg.contains("encryption_required") || msg.contains("encryption_failed") {
            return "平台要求加密登录载荷，但公钥校验失败，请刷新重试".to_string();
        }
    }
    if status_code == 429 {
        return "登录尝试过于频繁，已触发平台限流，请 1 分钟后再试".to_string();
    }
    let fallback = match status_code {
        401 | 403 => "账号、密码或验证码错误，请核对后重试".to_string(),
        404 => format!("未找到登录接口（{base_url}），请确认填写的是平台后端地址"),
        code => format!("登录失败（HTTP {code}）"),
    };
    extract_api_error(body, &fallback)
}

fn extract_api_error(body: &str, fallback: &str) -> String {
    if let Ok(json) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = json.get("message").and_then(Value::as_str) {
            if !msg.trim().is_empty() {
                return msg.to_string();
            }
        }
    }
    fallback.to_string()
}

fn make_idempotency_key(prefix: &str) -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("ottok-{prefix}-{ms}")
}

fn emit_upload_progress<F>(
    on_progress: &mut F,
    bytes_sent: u64,
    total_bytes: u64,
    chunks_done: usize,
    started: Instant,
    done: bool,
) where
    F: FnMut(TaskProgress),
{
    let secs = started.elapsed().as_secs_f64().max(0.001);
    let mb_s = ((bytes_sent as f64) / (1024.0 * 1024.0) / secs * 100.0).round() / 100.0;
    on_progress(TaskProgress {
        bytes_processed: bytes_sent,
        total_bytes,
        lines_processed: chunks_done as u64,
        throughput_mb_s: mb_s,
        done,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_platform_template_json_to_ottok_schema() {
        let tpl = PlatformFileTemplateSummary {
            id: 10,
            tenant_id: "t1".to_string(),
            template_code: "SETTLE_V1".to_string(),
            template_name: "日终清算文件".to_string(),
            file_format_type: "DELIMITED".to_string(),
            delimiter: "|".to_string(),
            charset: "UTF-8".to_string(),
            header_rows: 1,
            field_mappings: Some(
                r#"[{"columnIndex":0,"fieldName":"order_id","dataType":"STRING","nullable":false,"maxLength":32},{"columnIndex":1,"fieldName":"amount","dataType":"DECIMAL","nullable":false}]"#.to_string(),
            ),
            description: None,
        };
        let schema = convert_template_to_schema(&tpl);
        assert_eq!(schema.name, "SETTLE_V1");
        assert_eq!(schema.delimiter, '|');
        assert!(schema.has_header);
        assert_eq!(schema.column_rules.len(), 2);
        assert!(schema.column_rules[0].required);
        assert!(schema.column_rules[1].numeric_only);
    }

    #[test]
    fn rejects_invalid_base_url_scheme() {
        assert!(normalize_base_url("ftp://127.0.0.1").is_err());
        assert_eq!(
            normalize_base_url("http://localhost:8080/").unwrap(),
            "http://localhost:8080"
        );
    }

    #[test]
    fn formats_captcha_and_rate_limit_login_errors_friendly() {
        let captcha_err = format_login_error(
            403,
            r#"{"code":"CAPTCHA_REQUIRED","message":"error.auth.captcha_required"}"#,
            "http://localhost:18080",
        );
        assert!(captcha_err.contains("登录风控"));
        assert!(captcha_err.contains("15 分钟"));

        let rate_err = format_login_error(429, "", "http://localhost:18080");
        assert!(rate_err.contains("平台限流"));

        let cred_err = format_login_error(
            401,
            r#"{"code":"UNAUTHORIZED","message":"error.auth.invalid_credentials"}"#,
            "http://localhost:18080",
        );
        assert_eq!(cred_err, "账号或密码错误，请核对后重试");

        let replayed = format_login_error(
            401,
            r#"{"code":"UNAUTHORIZED","message":"error.auth.totp_code_replayed"}"#,
            "http://localhost:18080",
        );
        assert!(replayed.contains("刚刚已被使用"));

        let bad_totp = format_login_error(
            401,
            r#"{"code":"UNAUTHORIZED","message":"error.auth.totp_code_invalid"}"#,
            "http://localhost:18080",
        );
        assert!(bad_totp.contains("验证码或恢复码无效"));

        let expired = format_login_error(
            401,
            r#"{"code":"UNAUTHORIZED","message":"error.auth.mfa_challenge_expired"}"#,
            "http://localhost:18080",
        );
        assert!(expired.contains("二步验证已过期"));
    }

    #[test]
    fn extracts_trusted_device_cookie_and_formats_auth_statuses() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.append(
            reqwest::header::SET_COOKIE,
            reqwest::header::HeaderValue::from_static(
                "batch_console_trusted_device=tok_abc123; Path=/api/console/auth; HttpOnly; SameSite=Lax; Max-Age=2592000",
            ),
        );
        assert_eq!(
            extract_set_cookie_value(&headers, TRUSTED_DEVICE_COOKIE_NAME).as_deref(),
            Some("tok_abc123")
        );

        let mut cleared = reqwest::header::HeaderMap::new();
        cleared.append(
            reqwest::header::SET_COOKIE,
            reqwest::header::HeaderValue::from_static(
                "batch_console_trusted_device=; Path=/api/console/auth; Max-Age=0",
            ),
        );
        assert!(extract_set_cookie_value(&cleared, TRUSTED_DEVICE_COOKIE_NAME).is_none());

        assert!(
            format_non_authenticated_status("MFA_ENROLLMENT_REQUIRED").contains("绑定身份验证器")
        );
        assert!(format_non_authenticated_status("PASSWORD_CHANGE_REQUIRED").contains("修改密码"));
        assert!(format_non_authenticated_status("STEP_UP_REQUIRED").contains("高强度二次认证"));
    }
}
