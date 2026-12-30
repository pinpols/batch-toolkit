use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::atomic::{AtomicOutputFile, StagedFile};
use crate::inspect::{FileInspectOptions, InspectError, inspect_file_with_progress};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{ProgressEmitter, TaskProgress, is_cancelled};

/// `batch-platform` 入站 sidecar manifest 协议版本。
pub const SCHEMA_VERSION_INBOUND: &str = "file-sidecar-manifest-v1";
/// `batch-platform` 出站 dispatch sidecar manifest 协议版本。
pub const SCHEMA_VERSION_OUTBOUND: &str = "dispatch-sidecar-manifest-v1";
pub const CHECKSUM_TYPE_SHA256: &str = "SHA-256";
pub const CHECKSUM_SCOPE_RAW_OBJECT: &str = "RAW_OBJECT";
/// `.chk` 控制文件大小安全上限（1 MiB），防止误将大文件当作 `.chk` 读取。
const MAX_CHK_FILE_BYTES: u64 = 1024 * 1024;
/// 受预算目录 `.chk` 核验硬上限（防止 `u64::MAX` 绕过预算或触发 `Instant` 溢出）。
const MAX_BOUNDED_CHK_FILES: usize = 500;
const MAX_BOUNDED_CHK_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_BOUNDED_CHK_DURATION_MS: u64 = 60_000;

#[derive(Debug, Error)]
pub enum SidecarError {
    #[error(transparent)]
    Inspect(#[from] InspectError),
    #[error("读写 .chk 文件失败 {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error(".chk 内容格式非法: {0}")]
    InvalidFormat(String),
    #[error(".chk 安全校验失败: {0}")]
    SecurityViolation(String),
}

/// 生成 `.chk` 时的可选业务元数据参数（对齐 `batch-platform` 契约）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChkGenerateOptions {
    pub output_path: Option<String>,
    pub schema_version: Option<String>,
    pub biz_date: Option<String>,
    pub batch_no: Option<String>,
    pub record_count: Option<u64>,
    pub tenant_id: Option<String>,
    pub file_group_code: Option<String>,
    pub generated_at: Option<String>,
}

/// 对齐 `batch-platform` `file-sidecar-manifest-v1` / `dispatch-sidecar-manifest-v1` 的伴随校验清单。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChkManifest {
    pub schema_version: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub checksum_type: String,
    pub checksum_value: String,
    #[serde(default = "default_checksum_scope")]
    pub checksum_scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub biz_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_no: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_group_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generated_at: Option<String>,
}

fn default_checksum_scope() -> String {
    CHECKSUM_SCOPE_RAW_OBJECT.to_string()
}

/// 向下兼容早期 MVP `.chk` 格式（`{ fileName, byteSize, lineCount, sha256 }`）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyChkManifest {
    file_name: String,
    byte_size: u64,
    line_count: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChkVerifyResult {
    pub valid: bool,
    pub chk_path: String,
    pub expected: ChkManifest,
    pub actual: ChkManifest,
    pub mismatches: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FileArrivalIntegrityStatus {
    Verified,
    MissingChk,
    IntegrityFailed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryChkItem {
    pub file_name: String,
    pub file_path: String,
    pub chk_path: String,
    pub status: FileArrivalIntegrityStatus,
    pub size_bytes: Option<u64>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryChkVerifyReport {
    pub directory: String,
    pub total_files: usize,
    pub verified_count: usize,
    pub missing_chk_count: usize,
    pub failed_count: usize,
    pub all_verified: bool,
    pub items: Vec<DirectoryChkItem>,
}

/// 受预算约束的目录 `.chk` 核验配置。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryChkOptions {
    pub max_files: usize,
    pub max_total_bytes: u64,
    pub max_duration_ms: u64,
}

impl Default for DirectoryChkOptions {
    fn default() -> Self {
        Self {
            max_files: 200,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
            max_duration_ms: 30_000,
        }
    }
}

/// 受预算与路径围栏约束的目录 `.chk` 核验报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundedDirectoryChkVerifyReport {
    pub report: DirectoryChkVerifyReport,
    pub truncated: bool,
    pub skipped_files: usize,
    pub truncation_reason: Option<String>,
}

pub fn default_chk_path(data_file: &Path) -> PathBuf {
    let mut name = data_file.as_os_str().to_os_string();
    name.push(".chk");
    PathBuf::from(name)
}

/// 严格校验 `fileName` 不包含路径穿越字符（`..`、`/`、`\`、NUL）。
pub fn validate_safe_file_name(name: &str) -> Result<(), SidecarError> {
    if name.trim().is_empty()
        || name.contains("..")
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
    {
        return Err(SidecarError::SecurityViolation(format!(
            "fileName 非法（禁止空值或路径穿越字符）: {name}"
        )));
    }
    Ok(())
}

/// 严格校验 `checksumType`：仅允许 `SHA-256` / `SHA256`，明确拒绝 `MD5`。
pub fn validate_checksum_type(checksum_type: &str) -> Result<(), SidecarError> {
    let normalized = checksum_type.trim().to_ascii_uppercase();
    if normalized == "SHA-256" || normalized == "SHA256" {
        return Ok(());
    }
    if normalized == "MD5" {
        return Err(SidecarError::SecurityViolation(
            "协议拒绝 MD5 作为完整性证据，请上游切换为 SHA-256".to_string(),
        ));
    }
    Err(SidecarError::InvalidFormat(format!(
        "不支持的 checksumType: {checksum_type}（仅允许 SHA-256 / SHA256）"
    )))
}

/// 为数据文件生成默认 `file-sidecar-manifest-v1` 格式的 `<file>.chk`。
pub fn generate_chk_file(
    data_file: &Path,
    output_path: Option<&Path>,
) -> Result<(PathBuf, ChkManifest), SidecarError> {
    let opts = ChkGenerateOptions {
        output_path: output_path.map(|p| p.display().to_string()),
        ..Default::default()
    };
    generate_chk_file_with_progress(data_file, &opts, None, |_| {})
}

/// 带可选业务字段、进度回调与取消令牌的 `.chk` 生成入口。
pub fn generate_chk_file_with_progress<F>(
    data_file: &Path,
    options: &ChkGenerateOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<(PathBuf, ChkManifest), SidecarError>
where
    F: FnMut(TaskProgress),
{
    let target = options
        .output_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_chk_path(data_file));

    // 先校验目标 .chk 路径不与原数据文件指向同一实体，防止误传 `-o raw.csv` 覆盖原数据
    ensure_distinct_io_paths(&[data_file], &[&target])?;

    let (report, _) = inspect_file_with_progress(
        data_file,
        &FileInspectOptions::default(),
        cancel,
        on_progress,
    )?;
    validate_safe_file_name(&report.file_name)?;

    let schema_version = options
        .schema_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(SCHEMA_VERSION_INBOUND)
        .to_string();

    let manifest = ChkManifest {
        schema_version,
        file_name: report.file_name,
        size_bytes: report.byte_size,
        checksum_type: CHECKSUM_TYPE_SHA256.to_string(),
        checksum_value: report.sha256,
        checksum_scope: CHECKSUM_SCOPE_RAW_OBJECT.to_string(),
        biz_date: clean_opt(&options.biz_date),
        batch_no: clean_opt(&options.batch_no),
        record_count: options.record_count.or(Some(report.line_count)),
        tenant_id: clean_opt(&options.tenant_id),
        file_group_code: clean_opt(&options.file_group_code),
        generated_at: clean_opt(&options.generated_at).or_else(|| Some(current_utc_iso8601())),
    };

    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| SidecarError::InvalidFormat(e.to_string()))?;
    let mut atomic = AtomicOutputFile::create(&target).map_err(|source| SidecarError::Io {
        path: target.display().to_string(),
        source,
    })?;
    let writer = atomic.writer_mut().map_err(|source| SidecarError::Io {
        path: target.display().to_string(),
        source,
    })?;
    writer
        .write_all(format!("{json}\n").as_bytes())
        .map_err(|source| SidecarError::Io {
            path: target.display().to_string(),
            source,
        })?;
    atomic.commit().map_err(|source| SidecarError::Io {
        path: target.display().to_string(),
        source,
    })?;
    Ok((target, manifest))
}

/// 基于尚未提交的暂存数据文件计算 SHA-256 与行数，并生成待事务统一提交的暂存 `.chk` 文件。
/// 清单内 `fileName` 使用最终目标文件名（而非临时文件名），与数据文件同属一个 `OutputTransaction`。
pub fn stage_chk_for_staged_file(
    staged_data: &StagedFile,
    options: &ChkGenerateOptions,
    cancel: Option<&AtomicBool>,
) -> Result<(StagedFile, ChkManifest), SidecarError> {
    let final_data_path = staged_data.target_path();
    let chk_target = options
        .output_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_chk_path(final_data_path));

    ensure_distinct_io_paths(&[final_data_path], &[&chk_target])?;

    let final_file_name = final_data_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| {
            SidecarError::InvalidFormat(format!(
                "无法解析目标文件名: {}",
                final_data_path.display()
            ))
        })?
        .to_string();
    validate_safe_file_name(&final_file_name)?;

    let (report, _) = inspect_file_with_progress(
        staged_data.tmp_path(),
        &FileInspectOptions::default(),
        cancel,
        |_| {},
    )?;

    let schema_version = options
        .schema_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(SCHEMA_VERSION_INBOUND)
        .to_string();

    let manifest = ChkManifest {
        schema_version,
        file_name: final_file_name,
        size_bytes: report.byte_size,
        checksum_type: CHECKSUM_TYPE_SHA256.to_string(),
        checksum_value: report.sha256,
        checksum_scope: CHECKSUM_SCOPE_RAW_OBJECT.to_string(),
        biz_date: clean_opt(&options.biz_date),
        batch_no: clean_opt(&options.batch_no),
        record_count: options.record_count.or(Some(report.line_count)),
        tenant_id: clean_opt(&options.tenant_id),
        file_group_code: clean_opt(&options.file_group_code),
        generated_at: clean_opt(&options.generated_at).or_else(|| Some(current_utc_iso8601())),
    };

    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| SidecarError::InvalidFormat(e.to_string()))?;
    let mut atomic = AtomicOutputFile::create(&chk_target).map_err(|source| SidecarError::Io {
        path: chk_target.display().to_string(),
        source,
    })?;
    let writer = atomic.writer_mut().map_err(|source| SidecarError::Io {
        path: chk_target.display().to_string(),
        source,
    })?;
    writer
        .write_all(format!("{json}\n").as_bytes())
        .map_err(|source| SidecarError::Io {
            path: chk_target.display().to_string(),
            source,
        })?;
    let staged_chk = atomic.finish_staged().map_err(|source| SidecarError::Io {
        path: chk_target.display().to_string(),
        source,
    })?;
    Ok((staged_chk, manifest))
}

/// 核验数据文件与其 `.chk` 伴随文件是否完全一致。
pub fn verify_chk_file(
    data_file: &Path,
    chk_file: Option<&Path>,
) -> Result<ChkVerifyResult, SidecarError> {
    verify_chk_file_with_progress(data_file, chk_file, None, |_| {})
}

/// 带进度回调与取消令牌的 `.chk` 核验入口（对齐 `batch-platform` 协议并兼容旧版 `.chk`）。
pub fn verify_chk_file_with_progress<F>(
    data_file: &Path,
    chk_file: Option<&Path>,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<ChkVerifyResult, SidecarError>
where
    F: FnMut(TaskProgress),
{
    let chk_path = chk_file
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_chk_path(data_file));

    let chk_meta = fs::metadata(&chk_path).map_err(|source| SidecarError::Io {
        path: chk_path.display().to_string(),
        source,
    })?;
    if chk_meta.len() > MAX_CHK_FILE_BYTES {
        return Err(SidecarError::InvalidFormat(format!(
            ".chk 文件体积过大（{} 字节，上限 {} 字节）",
            chk_meta.len(),
            MAX_CHK_FILE_BYTES
        )));
    }

    let raw = fs::read_to_string(&chk_path).map_err(|source| SidecarError::Io {
        path: chk_path.display().to_string(),
        source,
    })?;
    let expected = parse_chk_manifest(&raw)?;
    validate_safe_file_name(&expected.file_name)?;
    validate_checksum_type(&expected.checksum_type)?;

    let (report, _) = inspect_file_with_progress(
        data_file,
        &FileInspectOptions::default(),
        cancel,
        on_progress,
    )?;

    let actual = ChkManifest {
        schema_version: expected.schema_version.clone(),
        file_name: report.file_name,
        size_bytes: report.byte_size,
        checksum_type: CHECKSUM_TYPE_SHA256.to_string(),
        checksum_value: report.sha256,
        checksum_scope: expected.checksum_scope.clone(),
        biz_date: expected.biz_date.clone(),
        batch_no: expected.batch_no.clone(),
        record_count: Some(report.line_count),
        tenant_id: expected.tenant_id.clone(),
        file_group_code: expected.file_group_code.clone(),
        generated_at: expected.generated_at.clone(),
    };

    let mut mismatches = Vec::new();
    if expected.file_name != actual.file_name {
        mismatches.push(format!(
            "fileName 不一致: expected={}, actual={}",
            expected.file_name, actual.file_name
        ));
    }
    if !expected
        .checksum_value
        .eq_ignore_ascii_case(&actual.checksum_value)
    {
        mismatches.push(format!(
            "checksumValue(SHA-256) 不一致: expected={}, actual={}",
            expected.checksum_value, actual.checksum_value
        ));
    }
    if expected.size_bytes != actual.size_bytes {
        mismatches.push(format!(
            "sizeBytes 不一致: expected={}, actual={}",
            expected.size_bytes, actual.size_bytes
        ));
    }
    if let Some(expected_records) = expected.record_count
        && Some(expected_records) != actual.record_count
    {
        mismatches.push(format!(
            "recordCount 不一致: expected={}, actual={}",
            expected_records,
            actual.record_count.unwrap_or(0)
        ));
    }

    Ok(ChkVerifyResult {
        valid: mismatches.is_empty(),
        chk_path: chk_path.display().to_string(),
        expected,
        actual,
        mismatches,
    })
}

/// 批量核验目录下所有数据文件与伴随 `.chk` 的完整性（模拟 `batch-platform` 到达组 `ALL_OF`）。
pub fn verify_directory_chk(dir: &Path) -> Result<DirectoryChkVerifyReport, SidecarError> {
    verify_directory_chk_with_progress(dir, None)
}

/// 带取消令牌的目录级 `.chk` 批量核验。
pub fn verify_directory_chk_with_progress(
    dir: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<DirectoryChkVerifyReport, SidecarError> {
    let entries = fs::read_dir(dir).map_err(|source| SidecarError::Io {
        path: dir.display().to_string(),
        source,
    })?;

    let mut data_files: Vec<PathBuf> = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|source| SidecarError::Io {
            path: dir.display().to_string(),
            source,
        })?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.to_ascii_lowercase().ends_with(".chk") {
            continue;
        }
        data_files.push(path);
    }
    data_files.sort();

    let worker_count = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(2)
        .clamp(1, 4)
        .min(data_files.len().max(1));

    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let aborted = AtomicBool::new(false);
    let mut indexed_items: Vec<(usize, DirectoryChkItem)> = Vec::with_capacity(data_files.len());
    let mut cancelled = false;

    std::thread::scope(|scope| {
        let (tx, rx) =
            std::sync::mpsc::channel::<Result<(usize, DirectoryChkItem), SidecarError>>();
        for _ in 0..worker_count {
            let tx_worker = tx.clone();
            let files_ref = &data_files;
            let next_ref = &next_idx;
            let aborted_ref = &aborted;
            scope.spawn(move || {
                loop {
                    if aborted_ref.load(std::sync::atomic::Ordering::Relaxed)
                        || is_cancelled(cancel)
                    {
                        aborted_ref.store(true, std::sync::atomic::Ordering::Relaxed);
                        let _ = tx_worker.send(Err(SidecarError::Inspect(InspectError::Cancelled)));
                        break;
                    }
                    let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(data_path) = files_ref.get(idx) else {
                        break;
                    };
                    match verify_single_dir_chk(data_path, cancel) {
                        Ok(item) => {
                            let _ = tx_worker.send(Ok((idx, item)));
                        }
                        Err(err) => {
                            aborted_ref.store(true, std::sync::atomic::Ordering::Relaxed);
                            let _ = tx_worker.send(Err(err));
                            break;
                        }
                    }
                }
            });
        }
        drop(tx);

        for msg in rx {
            match msg {
                Ok(pair) => indexed_items.push(pair),
                Err(_) => cancelled = true,
            }
        }
    });

    if cancelled {
        return Err(SidecarError::Inspect(InspectError::Cancelled));
    }

    indexed_items.sort_by_key(|(idx, _)| *idx);
    let mut items = Vec::with_capacity(indexed_items.len());
    let mut verified_count = 0usize;
    let mut missing_chk_count = 0usize;
    let mut failed_count = 0usize;

    for (_, item) in indexed_items {
        match item.status {
            FileArrivalIntegrityStatus::Verified => verified_count += 1,
            FileArrivalIntegrityStatus::MissingChk => missing_chk_count += 1,
            FileArrivalIntegrityStatus::IntegrityFailed => failed_count += 1,
        }
        items.push(item);
    }

    let total_files = items.len();
    Ok(DirectoryChkVerifyReport {
        directory: dir.display().to_string(),
        total_files,
        verified_count,
        missing_chk_count,
        failed_count,
        all_verified: total_files > 0 && missing_chk_count == 0 && failed_count == 0,
        items,
    })
}

/// 受预算与路径围栏约束的目录级 `.chk` 核验：
/// 枚举阶段即强制执行 `max_files` / `max_total_bytes` / `max_duration_ms`，
/// 并对每个数据文件及其已存在的配对 `.chk` 均调用 `path_filter` 防止符号链接越界或特殊文件阻塞。
/// 当报告被截断时，`report.all_verified` 恒为 `false`。
pub fn verify_directory_chk_bounded<P, F>(
    dir: &Path,
    options: &DirectoryChkOptions,
    mut path_filter: P,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<BoundedDirectoryChkVerifyReport, SidecarError>
where
    P: FnMut(&Path) -> Result<PathBuf, InspectError>,
    F: FnMut(TaskProgress),
{
    if is_cancelled(cancel) {
        return Err(SidecarError::Inspect(InspectError::Cancelled));
    }

    let started = Instant::now();
    let max_duration_ms = options
        .max_duration_ms
        .clamp(100, MAX_BOUNDED_CHK_DURATION_MS);
    let deadline = started.checked_add(Duration::from_millis(max_duration_ms));
    let max_files = options.max_files.clamp(1, MAX_BOUNDED_CHK_FILES);
    let max_total_bytes = options.max_total_bytes.clamp(1, MAX_BOUNDED_CHK_BYTES);

    let entries = fs::read_dir(dir).map_err(|source| SidecarError::Io {
        path: dir.display().to_string(),
        source,
    })?;

    let mut selected_files: Vec<(PathBuf, Option<PathBuf>, u64)> = Vec::new();
    let mut accumulated_bytes: u64 = 0;
    let mut truncated = false;
    let mut skipped_files = 0usize;
    let mut truncation_reason: Option<String> = None;

    for entry_res in entries {
        if is_cancelled(cancel) {
            return Err(SidecarError::Inspect(InspectError::Cancelled));
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            truncated = true;
            skipped_files += 1;
            truncation_reason = Some("MAX_DURATION_REACHED".to_string());
            break;
        }
        let entry = entry_res.map_err(|source| SidecarError::Io {
            path: dir.display().to_string(),
            source,
        })?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.to_ascii_lowercase().ends_with(".chk") {
            continue;
        }

        let sym_meta = fs::symlink_metadata(&path).map_err(|source| SidecarError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if sym_meta.file_type().is_dir() {
            continue;
        }
        // 跳过指向子目录的符号链接，避免中断整个目录核验；文件符号链接仍严格走 path_filter
        if sym_meta.file_type().is_symlink() && fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
            continue;
        }

        // 1. 校验数据文件本身（拦截符号链接逃逸与特殊文件）
        let canonical_data = path_filter(&path).map_err(SidecarError::Inspect)?;

        // 2. 校验配对 .chk（若存在，哪怕是符号链接或 FIFO，也必须通过路径围栏）
        let raw_chk = default_chk_path(&path);
        let validated_chk = if fs::symlink_metadata(&raw_chk).is_ok() {
            Some(path_filter(&raw_chk).map_err(SidecarError::Inspect)?)
        } else {
            let canon_chk = default_chk_path(&canonical_data);
            if fs::symlink_metadata(&canon_chk).is_ok() {
                Some(path_filter(&canon_chk).map_err(SidecarError::Inspect)?)
            } else {
                None
            }
        };

        let file_bytes = fs::metadata(&canonical_data)
            .map_err(|source| SidecarError::Io {
                path: canonical_data.display().to_string(),
                source,
            })?
            .len();

        if selected_files.len() >= max_files {
            truncated = true;
            skipped_files += 1;
            truncation_reason = Some("MAX_FILES_REACHED".to_string());
            break;
        }
        if accumulated_bytes.saturating_add(file_bytes) > max_total_bytes {
            truncated = true;
            skipped_files += 1;
            truncation_reason = Some("MAX_TOTAL_BYTES_REACHED".to_string());
            break;
        }

        accumulated_bytes = accumulated_bytes.saturating_add(file_bytes);
        selected_files.push((canonical_data, validated_chk, file_bytes));
    }

    selected_files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut emitter = ProgressEmitter::new(accumulated_bytes, on_progress);
    let mut items = Vec::with_capacity(selected_files.len());
    let mut verified_count = 0usize;
    let mut missing_chk_count = 0usize;
    let mut failed_count = 0usize;
    let mut processed_bytes: u64 = 0;

    for (idx, (data_path, validated_chk, file_bytes)) in selected_files.iter().enumerate() {
        if is_cancelled(cancel) {
            return Err(SidecarError::Inspect(InspectError::Cancelled));
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            truncated = true;
            skipped_files += selected_files.len().saturating_sub(idx);
            truncation_reason = Some("MAX_DURATION_REACHED".to_string());
            break;
        }

        let item = match validated_chk.as_deref() {
            Some(chk_path) => verify_single_dir_chk_with_explicit(data_path, chk_path, cancel)?,
            None => DirectoryChkItem {
                file_name: data_path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                file_path: data_path.display().to_string(),
                chk_path: default_chk_path(data_path).display().to_string(),
                status: FileArrivalIntegrityStatus::MissingChk,
                size_bytes: Some(*file_bytes),
                detail: "缺少伴随 .chk 校验文件".to_string(),
            },
        };

        match item.status {
            FileArrivalIntegrityStatus::Verified => verified_count += 1,
            FileArrivalIntegrityStatus::MissingChk => missing_chk_count += 1,
            FileArrivalIntegrityStatus::IntegrityFailed => failed_count += 1,
        }
        processed_bytes = processed_bytes.saturating_add(*file_bytes);
        emitter.maybe_emit(processed_bytes, (idx + 1) as u64);
        items.push(item);
    }

    emitter.finish(processed_bytes, items.len() as u64);
    let total_files = items.len();

    Ok(BoundedDirectoryChkVerifyReport {
        report: DirectoryChkVerifyReport {
            directory: dir.display().to_string(),
            total_files,
            verified_count,
            missing_chk_count,
            failed_count,
            all_verified: !truncated
                && total_files > 0
                && missing_chk_count == 0
                && failed_count == 0,
            items,
        },
        truncated,
        skipped_files,
        truncation_reason,
    })
}

fn verify_single_dir_chk_with_explicit(
    data_path: &Path,
    chk_path: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<DirectoryChkItem, SidecarError> {
    if is_cancelled(cancel) {
        return Err(SidecarError::Inspect(InspectError::Cancelled));
    }
    let file_name = data_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let size_bytes = fs::metadata(data_path).ok().map(|m| m.len());

    match verify_chk_file_with_progress(data_path, Some(chk_path), cancel, |_| {}) {
        Ok(res) if res.valid => Ok(DirectoryChkItem {
            file_name,
            file_path: data_path.display().to_string(),
            chk_path: chk_path.display().to_string(),
            status: FileArrivalIntegrityStatus::Verified,
            size_bytes: Some(res.actual.size_bytes),
            detail: "SHA-256、字节数与记录数全部一致".to_string(),
        }),
        Ok(res) => Ok(DirectoryChkItem {
            file_name,
            file_path: data_path.display().to_string(),
            chk_path: chk_path.display().to_string(),
            status: FileArrivalIntegrityStatus::IntegrityFailed,
            size_bytes: Some(res.actual.size_bytes),
            detail: res.mismatches.join("；"),
        }),
        Err(SidecarError::Inspect(InspectError::Cancelled)) => {
            Err(SidecarError::Inspect(InspectError::Cancelled))
        }
        Err(err) => Ok(DirectoryChkItem {
            file_name,
            file_path: data_path.display().to_string(),
            chk_path: chk_path.display().to_string(),
            status: FileArrivalIntegrityStatus::IntegrityFailed,
            size_bytes,
            detail: err.to_string(),
        }),
    }
}

fn verify_single_dir_chk(
    data_path: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<DirectoryChkItem, SidecarError> {
    if is_cancelled(cancel) {
        return Err(SidecarError::Inspect(InspectError::Cancelled));
    }
    let file_name = data_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let chk_path = default_chk_path(data_path);
    let size_bytes = fs::metadata(data_path).ok().map(|m| m.len());

    if !chk_path.exists() {
        return Ok(DirectoryChkItem {
            file_name,
            file_path: data_path.display().to_string(),
            chk_path: chk_path.display().to_string(),
            status: FileArrivalIntegrityStatus::MissingChk,
            size_bytes,
            detail: "缺少伴随 .chk 校验文件".to_string(),
        });
    }

    match verify_chk_file_with_progress(data_path, Some(&chk_path), cancel, |_| {}) {
        Ok(res) if res.valid => Ok(DirectoryChkItem {
            file_name,
            file_path: data_path.display().to_string(),
            chk_path: chk_path.display().to_string(),
            status: FileArrivalIntegrityStatus::Verified,
            size_bytes: Some(res.actual.size_bytes),
            detail: "SHA-256、字节数与记录数全部一致".to_string(),
        }),
        Ok(res) => Ok(DirectoryChkItem {
            file_name,
            file_path: data_path.display().to_string(),
            chk_path: chk_path.display().to_string(),
            status: FileArrivalIntegrityStatus::IntegrityFailed,
            size_bytes: Some(res.actual.size_bytes),
            detail: res.mismatches.join("；"),
        }),
        Err(SidecarError::Inspect(InspectError::Cancelled)) => {
            Err(SidecarError::Inspect(InspectError::Cancelled))
        }
        Err(err) => Ok(DirectoryChkItem {
            file_name,
            file_path: data_path.display().to_string(),
            chk_path: chk_path.display().to_string(),
            status: FileArrivalIntegrityStatus::IntegrityFailed,
            size_bytes,
            detail: err.to_string(),
        }),
    }
}

fn parse_chk_manifest(raw: &str) -> Result<ChkManifest, SidecarError> {
    if let Ok(v1) = serde_json::from_str::<ChkManifest>(raw) {
        if v1.schema_version.trim().is_empty() {
            return Err(SidecarError::InvalidFormat(
                "schemaVersion 不能为空".to_string(),
            ));
        }
        return Ok(v1);
    }
    if let Ok(legacy) = serde_json::from_str::<LegacyChkManifest>(raw) {
        return Ok(ChkManifest {
            schema_version: SCHEMA_VERSION_INBOUND.to_string(),
            file_name: legacy.file_name,
            size_bytes: legacy.byte_size,
            checksum_type: CHECKSUM_TYPE_SHA256.to_string(),
            checksum_value: legacy.sha256,
            checksum_scope: CHECKSUM_SCOPE_RAW_OBJECT.to_string(),
            biz_date: None,
            batch_no: None,
            record_count: Some(legacy.line_count),
            tenant_id: None,
            file_group_code: None,
            generated_at: None,
        });
    }
    Err(SidecarError::InvalidFormat(
        "无法解析为 file-sidecar-manifest-v1 或兼容 .chk JSON".to_string(),
    ))
}

fn clean_opt(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// 零外部依赖生成标准 UTC ISO-8601 时间戳（如 `2026-12-24T13:30:00Z`）。
fn current_utc_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant 算法：将自 1970-01-01 起的 UTC 天数转换为公历 `(year, month, day)`。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn generates_and_verifies_batch_platform_v1_chk_sidecar() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("orders.csv");
        fs::write(&data, "id,amt\n1,100\n2,200\n").unwrap();

        let opts = ChkGenerateOptions {
            biz_date: Some("2026-12-24".to_string()),
            batch_no: Some("B20261224001".to_string()),
            file_group_code: Some("settlement-daily".to_string()),
            tenant_id: Some("default-tenant".to_string()),
            ..Default::default()
        };
        let (chk_path, manifest) =
            generate_chk_file_with_progress(&data, &opts, None, |_| {}).unwrap();
        assert_eq!(manifest.schema_version, SCHEMA_VERSION_INBOUND);
        assert_eq!(manifest.checksum_type, CHECKSUM_TYPE_SHA256);
        assert_eq!(manifest.checksum_scope, CHECKSUM_SCOPE_RAW_OBJECT);
        assert_eq!(manifest.record_count, Some(3));
        assert_eq!(manifest.biz_date.as_deref(), Some("2026-12-24"));
        assert!(chk_path.exists());

        let verified = verify_chk_file(&data, None).unwrap();
        assert!(verified.valid);
        assert!(verified.mismatches.is_empty());

        let mut f = fs::OpenOptions::new().append(true).open(&data).unwrap();
        f.write_all(b"3,300\n").unwrap();

        let tampered = verify_chk_file(&data, None).unwrap();
        assert!(!tampered.valid);
        assert_eq!(tampered.mismatches.len(), 3);
    }

    #[test]
    fn rejects_md5_and_path_traversal_in_chk() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("orders.csv");
        fs::write(&data, "a,b\n1,2\n").unwrap();

        let md5_chk = dir.path().join("md5.chk");
        fs::write(
            &md5_chk,
            r#"{"schemaVersion":"file-sidecar-manifest-v1","fileName":"orders.csv","sizeBytes":8,"checksumType":"MD5","checksumValue":"abc"}"#,
        )
        .unwrap();
        let err = verify_chk_file(&data, Some(&md5_chk)).unwrap_err();
        assert!(matches!(err, SidecarError::SecurityViolation(_)));

        let evil_chk = dir.path().join("evil.chk");
        fs::write(
            &evil_chk,
            r#"{"schemaVersion":"file-sidecar-manifest-v1","fileName":"../orders.csv","sizeBytes":8,"checksumType":"SHA-256","checksumValue":"abc"}"#,
        )
        .unwrap();
        let err = verify_chk_file(&data, Some(&evil_chk)).unwrap_err();
        assert!(matches!(err, SidecarError::SecurityViolation(_)));
    }

    #[test]
    fn verifies_directory_batch_with_mixed_statuses() {
        let dir = tempdir().unwrap();
        let ok_file = dir.path().join("a_ok.csv");
        let missing_file = dir.path().join("b_missing.csv");
        let bad_file = dir.path().join("c_bad.csv");
        fs::write(&ok_file, "id\n1\n").unwrap();
        fs::write(&missing_file, "id\n2\n").unwrap();
        fs::write(&bad_file, "id\n3\n").unwrap();

        generate_chk_file(&ok_file, None).unwrap();
        generate_chk_file(&bad_file, None).unwrap();
        fs::write(&bad_file, "id\n3\n4\n").unwrap();

        let report = verify_directory_chk(dir.path()).unwrap();
        assert_eq!(report.total_files, 3);
        assert_eq!(report.verified_count, 1);
        assert_eq!(report.missing_chk_count, 1);
        assert_eq!(report.failed_count, 1);
        assert!(!report.all_verified);
    }

    #[test]
    fn rejects_chk_output_same_as_source_data_file() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("raw.csv");
        let original = "id,amt\n1,100\n2,200\n";
        fs::write(&data, original).unwrap();

        let err = generate_chk_file(&data, Some(&data)).unwrap_err();
        assert!(err.to_string().contains("同一文件"));
        assert_eq!(fs::read_to_string(&data).unwrap(), original);
    }

    #[test]
    fn bounded_directory_chk_enforces_limits_and_validates_paired_chk_jail() {
        use crate::path_guard::PathJail;

        let root = tempdir().unwrap();
        let allow = root.path().join("allow");
        let outside = root.path().join("outside");
        fs::create_dir_all(&allow).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let f1 = allow.join("a.csv");
        let f2 = allow.join("b.csv");
        fs::write(&f1, "id\n1\n").unwrap();
        fs::write(&f2, "id\n2\n").unwrap();
        generate_chk_file(&f1, None).unwrap();
        generate_chk_file(&f2, None).unwrap();

        let jail = PathJail::new(vec![allow.clone()], false).unwrap();
        let bounded = verify_directory_chk_bounded(
            &allow,
            &DirectoryChkOptions {
                max_files: 1,
                max_total_bytes: 1024 * 1024,
                max_duration_ms: 5_000,
            },
            |p| jail.validate_file(p),
            None,
            |_| {},
        )
        .unwrap();

        assert!(bounded.truncated);
        assert!(bounded.skipped_files >= 1);
        assert_eq!(bounded.report.total_files, 1);
        assert_eq!(bounded.report.verified_count, 1);
        // 截断报告绝不能宣称全目录 all_verified = true
        assert!(!bounded.report.all_verified);

        #[cfg(unix)]
        {
            // 跳过指向子目录的符号链接且 u64::MAX 不触发溢出
            let sub = allow.join("nested");
            fs::create_dir_all(&sub).unwrap();
            std::os::unix::fs::symlink(&sub, allow.join("nested_link")).unwrap();
            let ok_all = verify_directory_chk_bounded(
                &allow,
                &DirectoryChkOptions {
                    max_files: 10,
                    max_total_bytes: u64::MAX,
                    max_duration_ms: u64::MAX,
                },
                |p| jail.validate_file(p),
                None,
                |_| {},
            )
            .unwrap();
            assert_eq!(ok_all.report.verified_count, 2);
            assert!(ok_all.report.all_verified);

            let outside_chk = outside.join("c.csv.chk");
            fs::write(&outside_chk, "{}").unwrap();
            let f3 = allow.join("c.csv");
            fs::write(&f3, "id\n3\n").unwrap();
            std::os::unix::fs::symlink(&outside_chk, allow.join("c.csv.chk")).unwrap();

            let err = verify_directory_chk_bounded(
                &allow,
                &DirectoryChkOptions::default(),
                |p| jail.validate_file(p),
                None,
                |_| {},
            )
            .unwrap_err();
            assert!(err.to_string().contains("越权"));
        }
    }
}
