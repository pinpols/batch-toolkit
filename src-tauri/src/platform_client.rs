use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use batch_toolkit_core::{AtomicOutputFile, ColumnSchemaRule, OttokSchemaContract, TaskProgress};
use reqwest::blocking::{multipart, Client};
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

/// 可选的 OtterFlow 平台联动客户端（仅桌面端可用，默认未连接时不发起任何网络请求）。
/// `batch_console_token` HttpOnly Cookie 仅驻留内存 CookieJar，退出或断开即毁。
#[derive(Default, Clone)]
pub struct PlatformClientState {
    session: Arc<Mutex<Option<ActiveSession>>>,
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
    ) -> Result<PlatformSessionStatus, String> {
        let base_url = normalize_base_url(raw_base_url)?;
        let client = Client::builder()
            .cookie_store(true)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))?;

        let login_url = format!("{base_url}/api/console/auth/login");
        let resp = client
            .post(&login_url)
            .json(&serde_json::json!({
                "username": username.trim(),
                "password": password,
            }))
            .send()
            .map_err(|e| format!("连接平台失败（请检查地址与网络）: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            return Err(extract_api_error(
                &text,
                &format!("登录失败（HTTP {status}）"),
            ));
        }

        // 拉取当前用户画像（租户与角色）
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
            .unwrap_or(username)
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

    pub fn list_file_templates(&self) -> Result<Vec<PlatformFileTemplateSummary>, String> {
        let (base_url, tenant_id, client) = self.snapshot_session()?;
        let url = format!("{base_url}/api/console/file-templates");
        let resp = client
            .get(&url)
            .query(&[
                ("tenantId", tenant_id.as_str()),
                ("page", "1"),
                ("size", "100"),
            ])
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
        Ok(list)
    }

    pub fn list_upload_targets(
        &self,
    ) -> Result<(Vec<PlatformUploadTarget>, Vec<PlatformChannelSummary>), String> {
        let (base_url, tenant_id, client) = self.snapshot_session()?;
        let targets_url = format!("{base_url}/api/console/files/manual-upload-targets");
        let t_resp = client
            .get(&targets_url)
            .query(&[("tenantId", tenant_id.as_str())])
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
        let c_resp = client
            .get(&channels_url)
            .query(&[
                ("tenantId", tenant_id.as_str()),
                ("page", "1"),
                ("size", "100"),
            ])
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

    /// 流式分片上传大文件至 `batch-platform`，支持断点续传（自动跳过已落盘分片）与实时取消。
    pub fn upload_file_chunked<F>(
        &self,
        req: &PlatformUploadRequest,
        cancel: &AtomicBool,
        mut on_progress: F,
    ) -> Result<PlatformUploadReport, String>
    where
        F: FnMut(TaskProgress),
    {
        let started = Instant::now();
        let (base_url, tenant_id, client) = self.snapshot_session()?;
        let path = Path::new(&req.file_path);
        let meta = std::fs::metadata(path).map_err(|e| format!("无法读取本地文件: {e}"))?;
        let total_bytes = meta.len();
        if total_bytes == 0 {
            return Err("空文件无需上传".to_string());
        }
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| "无法解析文件名".to_string())?
            .to_string();

        // 动态调整分片大小，确保分片数不超过后端 10,000 片上限
        let min_chunk = total_bytes.div_ceil(MAX_CHUNKS).max(UPLOAD_CHUNK_BYTES);
        let chunk_size = min_chunk;
        let total_chunks = total_bytes.div_ceil(chunk_size) as usize;

        // 1. 获取或复用上传会话 fileId
        let file_id = if let Some(existing_id) = req.resume_file_id {
            existing_id
        } else {
            let presign_url = format!("{base_url}/api/console/files/presign-upload");
            let resp = client
                .post(&presign_url)
                .header("Idempotency-Key", make_idempotency_key("presign"))
                .query(&[
                    ("tenantId", tenant_id.as_str()),
                    ("channelCode", req.channel_code.trim()),
                    ("fileName", file_name.as_str()),
                ])
                .send()
                .map_err(|e| format!("创建上传会话失败: {e}"))?;
            if !resp.status().is_success() {
                let status = resp.status();
                let text = resp.text().unwrap_or_default();
                return Err(extract_api_error(
                    &text,
                    &format!("创建上传会话失败（HTTP {status}）"),
                ));
            }
            let body: Value = resp.json().map_err(|e| format!("解析上传会话失败: {e}"))?;
            let data = unwrap_data(&body)?;
            data.get("fileId")
                .and_then(Value::as_i64)
                .ok_or_else(|| "平台未返回有效的 fileId".to_string())?
        };

        // 2. 查询已落盘分片，支持断点续传跳过
        let mut uploaded_set: HashSet<usize> = HashSet::new();
        let chunks_url = format!("{base_url}/api/console/files/{file_id}/chunks");
        if let Ok(c_resp) = client
            .get(&chunks_url)
            .query(&[("tenantId", tenant_id.as_str())])
            .send()
        {
            if c_resp.status().is_success() {
                if let Ok(body) = c_resp.json::<Value>() {
                    if let Ok(data) = unwrap_data(&body) {
                        if let Some(arr) = data.get("uploadedChunks").and_then(Value::as_array) {
                            for idx in arr.iter().filter_map(Value::as_u64) {
                                uploaded_set.insert(idx as usize);
                            }
                        }
                    }
                }
            }
        }

        // 3. 逐片流式读取并上传（每次仅驻留单分片 4 MiB 内存）
        let mut file = File::open(path).map_err(|e| format!("打开本地文件失败: {e}"))?;
        let mut bytes_sent: u64 = 0;
        let mut skipped_chunks = 0usize;
        let total_chunks_str = total_chunks.to_string();

        for chunk_index in 0..total_chunks {
            if cancel.load(Ordering::Relaxed) {
                return Err(format!(
                    "上传已取消（可记录 fileId={file_id} 下次断点续传）"
                ));
            }
            let offset = (chunk_index as u64) * chunk_size;
            let len = (total_bytes - offset).min(chunk_size) as usize;
            if uploaded_set.contains(&chunk_index) {
                skipped_chunks += 1;
                bytes_sent += len as u64;
                emit_upload_progress(
                    &mut on_progress,
                    bytes_sent,
                    total_bytes,
                    chunk_index + 1,
                    started,
                    false,
                );
                continue;
            }

            file.seek(SeekFrom::Start(offset))
                .map_err(|e| format!("定位文件分片偏移失败: {e}"))?;
            let mut buf = vec![0u8; len];
            file.read_exact(&mut buf)
                .map_err(|e| format!("读取文件分片失败: {e}"))?;

            let part = multipart::Part::bytes(buf)
                .file_name(format!("{file_name}.part{chunk_index}"))
                .mime_str("application/octet-stream")
                .map_err(|e| format!("构造分片表单失败: {e}"))?;
            let form = multipart::Form::new().part("file", part);

            let put_url = format!("{base_url}/api/console/files/{file_id}/chunks/{chunk_index}");
            let resp = client
                .put(&put_url)
                .header(
                    "Idempotency-Key",
                    make_idempotency_key(&format!("chunk-{file_id}-{chunk_index}")),
                )
                .query(&[
                    ("tenantId", tenant_id.as_str()),
                    ("totalChunks", total_chunks_str.as_str()),
                ])
                .multipart(form)
                .send()
                .map_err(|e| {
                    format!("上传第 {} 片失败（fileId={file_id}）: {e}", chunk_index + 1)
                })?;
            if !resp.status().is_success() {
                let status = resp.status();
                let text = resp.text().unwrap_or_default();
                return Err(extract_api_error(
                    &text,
                    &format!(
                        "上传第 {} 片失败（HTTP {status}，fileId={file_id}）",
                        chunk_index + 1
                    ),
                ));
            }

            bytes_sent += len as u64;
            emit_upload_progress(
                &mut on_progress,
                bytes_sent,
                total_bytes,
                chunk_index + 1,
                started,
                false,
            );
        }

        // 4. 通知后端合并全部分片
        let complete_url = format!("{base_url}/api/console/files/{file_id}/chunks/complete");
        let comp_resp = client
            .post(&complete_url)
            .header(
                "Idempotency-Key",
                make_idempotency_key(&format!("complete-{file_id}")),
            )
            .query(&[("tenantId", tenant_id.as_str())])
            .json(&serde_json::json!({
                "totalChunks": total_chunks,
                "contentType": "application/octet-stream",
            }))
            .send()
            .map_err(|e| format!("合并分片请求失败: {e}"))?;
        if !comp_resp.status().is_success() {
            let status = comp_resp.status();
            let text = comp_resp.text().unwrap_or_default();
            return Err(extract_api_error(
                &text,
                &format!("合并分片失败（HTTP {status}）"),
            ));
        }

        // 5. 可选确认文件到达触发跑批
        let mut confirmed_arrival = false;
        if req.confirm_arrival {
            let confirm_url = format!("{base_url}/api/console/files/{file_id}/confirm-arrival");
            let c_resp = client
                .post(&confirm_url)
                .header(
                    "Idempotency-Key",
                    make_idempotency_key(&format!("confirm-{file_id}")),
                )
                .query(&[("tenantId", tenant_id.as_str())])
                .send()
                .map_err(|e| format!("确认文件到达失败: {e}"))?;
            if !c_resp.status().is_success() {
                let status = c_resp.status();
                let text = c_resp.text().unwrap_or_default();
                return Err(extract_api_error(
                    &text,
                    &format!("确认文件到达失败（HTTP {status}）"),
                ));
            }
            confirmed_arrival = true;
        }

        emit_upload_progress(
            &mut on_progress,
            total_bytes,
            total_bytes,
            total_chunks,
            started,
            true,
        );

        Ok(PlatformUploadReport {
            file_id,
            file_name,
            total_bytes,
            total_chunks,
            skipped_chunks,
            confirmed_arrival,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// 一键从平台流式下载指定文件的失败错误行 CSV 到本地（原子写防损坏）。
    pub fn download_file_errors(
        &self,
        file_id: i64,
        save_path: &str,
    ) -> Result<PlatformErrorDownloadReport, String> {
        let (base_url, tenant_id, client) = self.snapshot_session()?;
        let url = format!("{base_url}/api/console/files/{file_id}/errors/export");
        let mut resp = client
            .get(&url)
            .query(&[("tenantId", tenant_id.as_str())])
            .send()
            .map_err(|e| format!("请求失败错误行导出失败: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            return Err(extract_api_error(
                &text,
                &format!("下载失败错误行失败（HTTP {status}）"),
            ));
        }

        let mut atomic_out = AtomicOutputFile::create(Path::new(save_path))
            .map_err(|e| format!("创建本地导出文件失败: {e}"))?;
        let writer = atomic_out
            .writer_mut()
            .map_err(|e| format!("获取本地写入缓冲失败: {e}"))?;
        let bytes_written = std::io::copy(&mut resp, writer)
            .map_err(|e| format!("流式写入错误行 CSV 失败: {e}"))?;
        atomic_out
            .commit()
            .map_err(|e| format!("提交错误行文件失败: {e}"))?;

        Ok(PlatformErrorDownloadReport {
            file_id,
            saved_path: save_path.to_string(),
            bytes_written,
        })
    }
}

/// 将平台 `ConsoleFileTemplateResponse` 映射为 OttoK 本地校验契约 `.ottok-schema.json`。
pub fn convert_template_to_schema(tpl: &PlatformFileTemplateSummary) -> OttokSchemaContract {
    let delimiter = tpl.delimiter.chars().next().unwrap_or(',');
    let mut column_rules = Vec::new();
    if let Some(raw) = tpl.field_mappings.as_deref() {
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(raw) {
            for (idx, item) in arr.iter().enumerate() {
                let col_idx = item
                    .get("columnIndex")
                    .or_else(|| item.get("index"))
                    .and_then(Value::as_u64)
                    .map(|v| v as usize)
                    .unwrap_or(idx);
                let name = item
                    .get("fieldName")
                    .or_else(|| item.get("targetField"))
                    .or_else(|| item.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("field")
                    .to_string();
                let data_type = item
                    .get("dataType")
                    .or_else(|| item.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or("STRING")
                    .to_ascii_uppercase();
                let nullable = item
                    .get("nullable")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let max_len = item
                    .get("maxLength")
                    .and_then(Value::as_u64)
                    .map(|v| v as usize);
                column_rules.push(ColumnSchemaRule {
                    column_index: col_idx,
                    name,
                    required: !nullable,
                    min_len: None,
                    max_len,
                    numeric_only: data_type.contains("DEC")
                        || data_type.contains("NUM")
                        || data_type.contains("INT"),
                    iso_date: data_type.contains("DATE"),
                    allowed_values: Vec::new(),
                });
            }
        }
    }

    OttokSchemaContract {
        schema_version: "ottok-schema-v1".to_string(),
        name: tpl.template_code.clone(),
        description: Some(
            tpl.description
                .clone()
                .unwrap_or_else(|| format!("从 OtterFlow 平台拉取：{}", tpl.template_name)),
        ),
        delimiter,
        csv_quoted: true,
        has_header: tpl.header_rows > 0,
        amount_column: None,
        trailer: None,
        column_rules,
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
}
