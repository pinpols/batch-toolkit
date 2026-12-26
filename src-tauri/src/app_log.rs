//! 工具端滚动运行日志与脱敏排障诊断摘要（单文件上限 5 MiB，最多保留 3 份归档，总占用 < 20 MiB）。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::history::{resolve_data_dir_pub, LocalHistoryStore};

const DEFAULT_MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const MAX_ROTATED_FILES: usize = 3;
const DEFAULT_RELEASE_API_URL: &str =
    "https://api.github.com/repos/pinpols/batch-toolkit/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalDataCleanupReport {
    pub data_dir: String,
    pub log_dir: String,
    pub removed_files: Vec<String>,
    pub cli_uninstalled: bool,
    pub platform: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSummary {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub cpu_cores: usize,
    pub log_dir: String,
    pub log_file: String,
    pub log_size_bytes: u64,
    pub recent_task_count: usize,
    pub summary_text: String,
}

pub struct AppLogger {
    log_dir: PathBuf,
    max_bytes: u64,
    lock: Mutex<()>,
}

impl Default for AppLogger {
    fn default() -> Self {
        Self::with_dir_and_limit(resolve_data_dir_pub().join("logs"), DEFAULT_MAX_LOG_BYTES)
    }
}

impl AppLogger {
    pub fn with_dir_and_limit(log_dir: PathBuf, max_bytes: u64) -> Self {
        Self {
            log_dir,
            max_bytes: max_bytes.max(1024),
            lock: Mutex::new(()),
        }
    }

    pub fn log_file_path(&self) -> PathBuf {
        self.log_dir.join("ottok.log")
    }

    /// 写入一条脱敏滚动日志（自动按字节上限轮转 `.1`..`.3`）。
    pub fn log(&self, level: &str, scope: &str, message: &str) {
        let Ok(_guard) = self.lock.lock() else {
            return;
        };
        if fs::create_dir_all(&self.log_dir).is_err() {
            return;
        }
        let path = self.log_file_path();
        if let Ok(meta) = fs::metadata(&path) {
            if meta.len() >= self.max_bytes {
                self.rotate_locked();
            }
        }
        let ts = format_utc_timestamp();
        let clean = sanitize_log_message(message);
        let line = format!("[{ts}] [{}] [{}] {clean}\n", level.to_uppercase(), scope);
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn rotate_locked(&self) {
        let base = self.log_file_path();
        // 删除最老归档 .3，依次向后平移 .2 -> .3, .1 -> .2, base -> .1
        let oldest = self.log_dir.join(format!("ottok.log.{MAX_ROTATED_FILES}"));
        let _ = fs::remove_file(&oldest);
        for idx in (1..MAX_ROTATED_FILES).rev() {
            let src = self.log_dir.join(format!("ottok.log.{idx}"));
            let dst = self.log_dir.join(format!("ottok.log.{}", idx + 1));
            if src.exists() {
                let _ = fs::rename(&src, &dst);
            }
        }
        if base.exists() {
            let dst = self.log_dir.join("ottok.log.1");
            let _ = fs::rename(&base, &dst);
        }
    }

    /// 构造脱敏排障诊断摘要（版本号、OS/CPU、最近任务台账摘要、最近 40 行运行日志）。
    pub fn build_diagnostic_summary(&self, history: &LocalHistoryStore) -> DiagnosticSummary {
        let log_file = self.log_file_path();
        let log_size_bytes = fs::metadata(&log_file).map(|m| m.len()).unwrap_or(0);
        let recent = history.list_history(15).unwrap_or_default();
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);

        let log_tail = read_tail_lines(&log_file, 40);
        let mut lines = Vec::new();
        lines.push(format!(
            "OttoK v{} | {} ({}) | {} CPU cores",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            cpu_cores
        ));
        lines.push(format!(
            "Log: {} ({} bytes)",
            log_file.display(),
            log_size_bytes
        ));
        lines.push(String::new());
        lines.push(format!("=== Recent Tasks ({}) ===", recent.len()));
        for item in &recent {
            lines.push(format!(
                "- [{}] {} ({}) {}ms: {}",
                item.status,
                item.module,
                item.label,
                item.duration_ms,
                sanitize_log_message(&item.summary)
            ));
        }
        lines.push(String::new());
        lines.push("=== Recent App Log (tail 40) ===".to_string());
        if log_tail.is_empty() {
            lines.push("(empty)".to_string());
        } else {
            lines.extend(log_tail);
        }

        DiagnosticSummary {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            cpu_cores,
            log_dir: self.log_dir.display().to_string(),
            log_file: log_file.display().to_string(),
            log_size_bytes,
            recent_task_count: recent.len(),
            summary_text: lines.join("\n"),
        }
    }
}

fn read_tail_lines(path: &Path, limit: usize) -> Vec<String> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let all: Vec<&str> = raw.lines().collect();
    let start = all.len().saturating_sub(limit);
    all[start..].iter().map(|s| (*s).to_string()).collect()
}

/// 清理换行与脱敏敏感键值（严禁落盘密码、Cookie、Token）。
pub fn sanitize_log_message(raw: &str) -> String {
    let single_line: String = raw
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .take(500)
        .collect();
    let lower = single_line.to_ascii_lowercase();
    if lower.contains("password=")
        || lower.contains("cookie:")
        || lower.contains("authorization:")
        || lower.contains("batch_console_token")
    {
        "[REDACTED_SENSITIVE_LOG]".to_string()
    } else {
        single_line
    }
}

fn format_utc_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let h = rem / 3600;
    let m = (rem % 3600) / 60;
    let s = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mon = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if mon <= 2 { y + 1 } else { y };
    format!("{year:04}-{mon:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

fn parse_semver_tuple(raw: &str) -> (u64, u64, u64) {
    let cleaned = raw.trim().trim_start_matches('v').trim_start_matches('V');
    let core = cleaned.split('-').next().unwrap_or(cleaned);
    let mut parts = core.split('.').map(|s| s.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

#[tauri::command]
pub fn cmd_log_frontend_event(
    level: String,
    scope: String,
    message: String,
    logger: State<'_, AppLogger>,
) {
    logger.log(&level, &scope, &message);
}

#[tauri::command]
pub fn cmd_get_diagnostic_summary(
    logger: State<'_, AppLogger>,
    history: State<'_, LocalHistoryStore>,
) -> DiagnosticSummary {
    logger.build_diagnostic_summary(&history)
}

/// 仅在用户主动点击「检查更新」时发起单次只读请求（平时 0 网络请求，支持自定义内网 latest.json 地址）。
#[tauri::command]
pub async fn cmd_check_app_update(
    endpoint: Option<String>,
    logger: State<'_, AppLogger>,
) -> Result<AppUpdateCheckResult, String> {
    let url = endpoint
        .map(|s| s.trim().to_string())
        .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
        .unwrap_or_else(|| DEFAULT_RELEASE_API_URL.to_string());
    let current = env!("CARGO_PKG_VERSION").to_string();
    let url_clone = url.clone();

    let result =
        tauri::async_runtime::spawn_blocking(move || -> Result<AppUpdateCheckResult, String> {
            let client = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .user_agent(format!("OttoK/{current}"))
                .build()
                .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))?;
            let resp = client
                .get(&url_clone)
                .send()
                .map_err(|e| format!("无法连接更新源（离线环境可忽略）：{e}"))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(AppUpdateCheckResult {
                    current_version: current.clone(),
                    latest_version: current,
                    has_update: false,
                    release_url: "https://github.com/pinpols/batch-toolkit/releases".to_string(),
                    notes: "暂未发布正式版，当前已是最新本地版本".to_string(),
                });
            }
            if !resp.status().is_success() {
                return Err(format!("检查更新失败（HTTP {}）", resp.status().as_u16()));
            }
            let body: serde_json::Value = resp
                .json()
                .map_err(|e| format!("解析更新元数据失败: {e}"))?;

            let raw_tag = body
                .get("tag_name")
                .or_else(|| body.get("version"))
                .and_then(|v| v.as_str())
                .unwrap_or(&current);
            let latest = raw_tag.trim().trim_start_matches('v').to_string();
            let release_url = body
                .get("html_url")
                .or_else(|| body.get("url"))
                .and_then(|v| v.as_str())
                .unwrap_or("https://github.com/pinpols/batch-toolkit/releases/latest")
                .to_string();
            let notes = body
                .get("body")
                .or_else(|| body.get("notes"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .chars()
                .take(600)
                .collect();
            let has_update = parse_semver_tuple(&latest) > parse_semver_tuple(&current);
            Ok(AppUpdateCheckResult {
                current_version: current,
                latest_version: latest,
                has_update,
                release_url,
                notes,
            })
        })
        .await
        .map_err(|e| format!("更新检查任务异常: {e}"))?;

    match &result {
        Ok(r) => logger.log(
            "info",
            "updater",
            &format!(
                "checked updates from {url}: current={} latest={} has_update={}",
                r.current_version, r.latest_version, r.has_update
            ),
        ),
        Err(err) => logger.log("warn", "updater", err),
    }
    result
}

/// 仅清理 OttoK 自有本地数据（日志、任务历史、崩溃恢复点、重命名撤销日志），绝不触碰任何用户业务数据文件。
pub fn cleanup_local_data_in_dir(data_dir: &Path, log_dir: &Path) -> Result<Vec<String>, String> {
    let mut removed = Vec::new();
    let known_state_files = [
        "history.jsonl",
        "session-recovery.json",
        "rename-journal.json",
    ];
    for name in known_state_files {
        let p = data_dir.join(name);
        if p.is_file() {
            fs::remove_file(&p).map_err(|e| format!("删除 {} 失败: {e}", p.display()))?;
            removed.push(p.display().to_string());
        }
    }

    let mut known_log_files = vec!["ottok.log".to_string()];
    for idx in 1..=MAX_ROTATED_FILES {
        known_log_files.push(format!("ottok.log.{idx}"));
    }
    for name in known_log_files {
        let p = log_dir.join(&name);
        if p.is_file() {
            fs::remove_file(&p).map_err(|e| format!("删除 {} 失败: {e}", p.display()))?;
            removed.push(p.display().to_string());
        }
    }

    // 若日志目录或数据目录已清空则顺手移除空目录（仅当空时才移除，防止误删非空目录）
    if log_dir.is_dir() && fs::read_dir(log_dir).is_ok_and(|mut it| it.next().is_none()) {
        let _ = fs::remove_dir(log_dir);
    }
    if data_dir.is_dir() && fs::read_dir(data_dir).is_ok_and(|mut it| it.next().is_none()) {
        let _ = fs::remove_dir(data_dir);
    }

    Ok(removed)
}

#[tauri::command]
pub async fn cmd_cleanup_local_data(
    also_uninstall_cli: bool,
) -> Result<LocalDataCleanupReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data_dir = resolve_data_dir_pub();
        let log_dir = data_dir.join("logs");
        let removed_files = cleanup_local_data_in_dir(&data_dir, &log_dir)?;

        let cli_uninstalled = if also_uninstall_cli {
            crate::cli_installer::uninstall_cli_from_path()?;
            true
        } else {
            false
        };

        let platform = if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(target_os = "windows") {
            "windows"
        } else {
            "linux"
        };

        let next_step = match platform {
            "macos" => "现在可将 OttoK.app 拖入废纸篓完成卸载。",
            "windows" => "现在可在系统「设置 → 应用」中卸载 OttoK。",
            _ => "现在可直接移除 OttoK 安装包或 AppImage 完成卸载。",
        };
        let cli_note = if cli_uninstalled {
            "并已卸载 ottok 命令行及 PATH 配置；"
        } else {
            ""
        };
        let message = format!(
            "已清理 {} 项本地状态与日志文件，{}{}",
            removed_files.len(),
            cli_note,
            next_step
        );

        Ok(LocalDataCleanupReport {
            data_dir: data_dir.display().to_string(),
            log_dir: log_dir.display().to_string(),
            removed_files,
            cli_uninstalled,
            platform: platform.to_string(),
            message,
        })
    })
    .await
    .map_err(|e| format!("清理任务异常: {e}"))?
}

/// 确保本机数据目录存在并在系统文件管理器（Finder / Explorer）中直接打开。
#[tauri::command]
pub async fn cmd_open_local_data_dir() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_data_dir_pub();
        fs::create_dir_all(&dir)
            .map_err(|e| format!("无法初始化本地目录 {}: {e}", dir.display()))?;

        #[cfg(target_os = "macos")]
        let status = std::process::Command::new("open").arg(&dir).status();

        #[cfg(target_os = "windows")]
        let status = std::process::Command::new("explorer").arg(&dir).status();

        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        let status = std::process::Command::new("xdg-open").arg(&dir).status();

        let status = status.map_err(|e| format!("无法打开系统文件管理器: {e}"))?;
        if status.success() {
            Ok(dir.display().to_string())
        } else {
            #[cfg(target_os = "windows")]
            {
                Ok(dir.display().to_string())
            }
            #[cfg(not(target_os = "windows"))]
            {
                Err(format!(
                    "打开系统文件管理器失败（退出码 {:?}）",
                    status.code()
                ))
            }
        }
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_up_ottok_state_and_log_files_only() {
        let dir = std::env::temp_dir().join("ottok_local_data_cleanup_test");
        let _ = fs::remove_dir_all(&dir);
        let log_dir = dir.join("logs");
        fs::create_dir_all(&log_dir).unwrap();
        fs::write(dir.join("history.jsonl"), "{}\n").unwrap();
        fs::write(dir.join("session-recovery.json"), "[]").unwrap();
        fs::write(dir.join("rename-journal.json"), "[]").unwrap();
        fs::write(log_dir.join("ottok.log"), "log").unwrap();
        fs::write(log_dir.join("ottok.log.1"), "old").unwrap();
        // 模拟用户误放在目录里的其他文件，不得被删除
        fs::write(dir.join("user_note.txt"), "keep me").unwrap();

        let removed = cleanup_local_data_in_dir(&dir, &log_dir).unwrap();
        assert_eq!(removed.len(), 5);
        assert!(!dir.join("history.jsonl").exists());
        assert!(!log_dir.exists());
        assert_eq!(
            fs::read_to_string(dir.join("user_note.txt")).unwrap(),
            "keep me"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotates_log_files_within_cap_and_redacts_secrets() {
        let dir = std::env::temp_dir().join("ottok_app_log_rotation_test");
        let _ = fs::remove_dir_all(&dir);
        let logger = AppLogger::with_dir_and_limit(dir.clone(), 1024);

        for i in 0..40 {
            logger.log("info", "test", &format!("event #{i} {}", "x".repeat(80)));
        }
        logger.log("warn", "auth", "Cookie: batch_console_token=secret123");

        assert!(dir.join("ottok.log").exists());
        assert!(dir.join("ottok.log.1").exists());
        assert!(!dir.join("ottok.log.4").exists());

        let current = fs::read_to_string(dir.join("ottok.log")).unwrap();
        assert!(!current.contains("secret123"));
        assert!(current.contains("[REDACTED_SENSITIVE_LOG]"));

        let _ = fs::remove_dir_all(&dir);
    }
}
