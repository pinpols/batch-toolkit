use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use batch_toolkit_core::{AtomicOutputFile, ColumnSchemaRule, OttokSchemaContract, TaskProgress};
use reqwest::blocking::multipart;
use serde_json::Value;

use super::{
    emit_upload_progress, extract_api_error, make_idempotency_key, unwrap_data,
    PlatformClientState, PlatformErrorDownloadReport, PlatformFileTemplateSummary,
    PlatformUploadReport, PlatformUploadRequest, MAX_CHUNKS, UPLOAD_CHUNK_BYTES,
};

impl PlatformClientState {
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
