use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::inspect::{FileInspectOptions, InspectError, inspect_file_with_progress};
use crate::progress::{ProgressEmitter, TaskProgress, is_cancelled};
use crate::sniff::sniff_file;

/// 目录批量并发巡检的最大工作线程数上限（兼顾多核吞吐与磁盘 I/O 队列稳定性）。
const MAX_DIR_WORKERS: usize = 4;
/// 受预算目录巡检的硬上限（防止调用方传入 `u64::MAX` 绕过预算或触发 `Instant` 溢出）。
const MAX_BOUNDED_DIR_FILES: usize = 500;
const MAX_BOUNDED_DIR_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_BOUNDED_DIR_DURATION_MS: u64 = 60_000;

/// 受预算约束的目录批量预检配置。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryInspectOptions {
    pub delimiter: Option<char>,
    pub max_files: usize,
    pub max_total_bytes: u64,
    pub max_duration_ms: u64,
}

impl Default for DirectoryInspectOptions {
    fn default() -> Self {
        Self {
            delimiter: None,
            max_files: 200,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
            max_duration_ms: 30_000,
        }
    }
}

/// 受预算与路径围栏约束的目录批量预检报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundedDirectoryInspectReport {
    pub report: DirectoryInspectReport,
    pub truncated: bool,
    pub skipped_files: usize,
    pub truncation_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryInspectItem {
    pub file_name: String,
    pub file_path: String,
    pub byte_size: u64,
    pub line_count: u64,
    pub invalid_utf8_lines: u64,
    pub format_mismatch_lines: u64,
    pub has_utf8_bom: bool,
    pub line_ending: String,
    pub healthy: bool,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryInspectReport {
    pub directory: String,
    pub total_files: usize,
    pub healthy_files: usize,
    pub unhealthy_files: usize,
    pub total_bytes: u64,
    pub total_lines: u64,
    pub items: Vec<DirectoryInspectItem>,
    pub elapsed_ms: u64,
}

/// 批量流式预检目录下全部数据文件（自动跳过 `.chk` 与隐藏文件），汇总全局体检报告。
pub fn inspect_directory_with_progress<F>(
    dir_path: &Path,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<DirectoryInspectReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let started = Instant::now();
    let entries = std::fs::read_dir(dir_path).map_err(|source| InspectError::Io {
        path: dir_path.display().to_string(),
        source,
    })?;

    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| InspectError::Io {
            path: dir_path.display().to_string(),
            source,
        })?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with('.') || name.ends_with(".chk") {
            continue;
        }
        files.push(path);
    }
    files.sort();

    let total_dir_bytes: u64 = files
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
        .sum();
    let mut emitter = ProgressEmitter::new(total_dir_bytes, on_progress);

    let worker_count = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(2)
        .clamp(1, MAX_DIR_WORKERS)
        .min(files.len().max(1));

    let next_idx = AtomicUsize::new(0);
    let aborted = AtomicBool::new(false);

    enum WorkerEvent {
        Done(usize, DirectoryInspectItem),
        Err(InspectError),
    }

    let mut indexed_items: Vec<(usize, DirectoryInspectItem)> = Vec::with_capacity(files.len());
    let mut first_err: Option<InspectError> = None;

    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::channel::<WorkerEvent>();
        for _ in 0..worker_count {
            let tx_worker = tx.clone();
            let files_ref = &files;
            let next_ref = &next_idx;
            let aborted_ref = &aborted;
            scope.spawn(move || {
                loop {
                    if aborted_ref.load(Ordering::Relaxed) || is_cancelled(cancel) {
                        aborted_ref.store(true, Ordering::Relaxed);
                        let _ = tx_worker.send(WorkerEvent::Err(InspectError::Cancelled));
                        break;
                    }
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files_ref.get(idx) else {
                        break;
                    };
                    match inspect_single_dir_file(path, cancel) {
                        Ok(item) => {
                            let _ = tx_worker.send(WorkerEvent::Done(idx, item));
                        }
                        Err(err) => {
                            aborted_ref.store(true, Ordering::Relaxed);
                            let _ = tx_worker.send(WorkerEvent::Err(err));
                            break;
                        }
                    }
                }
            });
        }
        drop(tx);

        let mut processed_bytes: u64 = 0;
        let mut processed_lines: u64 = 0;
        for event in rx {
            match event {
                WorkerEvent::Done(idx, item) => {
                    processed_bytes += item.byte_size;
                    processed_lines += item.line_count;
                    emitter.maybe_emit(processed_bytes, processed_lines);
                    indexed_items.push((idx, item));
                }
                WorkerEvent::Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }
    });

    if let Some(err) = first_err {
        return Err(err);
    }

    indexed_items.sort_by_key(|(idx, _)| *idx);
    let mut items = Vec::with_capacity(indexed_items.len());
    let mut healthy_files = 0usize;
    let mut unhealthy_files = 0usize;
    let mut total_bytes: u64 = 0;
    let mut total_lines: u64 = 0;

    for (_, item) in indexed_items {
        if item.healthy {
            healthy_files += 1;
        } else {
            unhealthy_files += 1;
        }
        total_bytes += item.byte_size;
        total_lines += item.line_count;
        items.push(item);
    }

    emitter.finish(total_bytes, total_lines);

    Ok(DirectoryInspectReport {
        directory: dir_path.to_string_lossy().to_string(),
        total_files: items.len(),
        healthy_files,
        unhealthy_files,
        total_bytes,
        total_lines,
        items,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// 受文件数、总字节数、超时与路径围栏约束的目录批量流式预检。
/// 在目录枚举阶段即实时执行预算限制，并对每个成员文件调用 `path_filter`（如 `PathJail::validate_file`）。
pub fn inspect_directory_bounded<P, F>(
    dir_path: &Path,
    options: &DirectoryInspectOptions,
    mut path_filter: P,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<BoundedDirectoryInspectReport, InspectError>
where
    P: FnMut(&Path) -> Result<PathBuf, InspectError>,
    F: FnMut(TaskProgress),
{
    if is_cancelled(cancel) {
        return Err(InspectError::Cancelled);
    }

    let started = Instant::now();
    let max_duration_ms = options
        .max_duration_ms
        .clamp(100, MAX_BOUNDED_DIR_DURATION_MS);
    let deadline = started.checked_add(Duration::from_millis(max_duration_ms));
    let max_files = options.max_files.clamp(1, MAX_BOUNDED_DIR_FILES);
    let max_total_bytes = options.max_total_bytes.clamp(1, MAX_BOUNDED_DIR_BYTES);

    let entries = std::fs::read_dir(dir_path).map_err(|source| InspectError::Io {
        path: dir_path.display().to_string(),
        source,
    })?;

    let mut selected_files: Vec<(PathBuf, u64)> = Vec::new();
    let mut accumulated_bytes: u64 = 0;
    let mut truncated = false;
    let mut skipped_files = 0usize;
    let mut truncation_reason: Option<String> = None;

    for entry in entries {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            truncated = true;
            skipped_files += 1;
            truncation_reason = Some("MAX_DURATION_REACHED".to_string());
            break;
        }
        let entry = entry.map_err(|source| InspectError::Io {
            path: dir_path.display().to_string(),
            source,
        })?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.to_ascii_lowercase().ends_with(".chk") {
            continue;
        }

        let sym_meta = std::fs::symlink_metadata(&path).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if sym_meta.file_type().is_dir() {
            continue;
        }
        // 跳过指向子目录的符号链接（不递归枚举、也不中断整目录扫描），指向文件的符号链接继续经 path_filter 校验
        if sym_meta.file_type().is_symlink() && std::fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
            continue;
        }

        // 所有非目录成员（含符号链接与特殊文件）均必须通过路径围栏校验
        let canonical = path_filter(&path)?;
        let file_bytes = std::fs::metadata(&canonical)
            .map_err(|source| InspectError::Io {
                path: canonical.display().to_string(),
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
        selected_files.push((canonical, file_bytes));
    }

    selected_files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut emitter = ProgressEmitter::new(accumulated_bytes, on_progress);
    let mut items = Vec::with_capacity(selected_files.len());
    let mut healthy_files = 0usize;
    let mut unhealthy_files = 0usize;
    let mut total_bytes: u64 = 0;
    let mut total_lines: u64 = 0;

    for (idx, (path, _)) in selected_files.iter().enumerate() {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            truncated = true;
            skipped_files += selected_files.len().saturating_sub(idx);
            truncation_reason = Some("MAX_DURATION_REACHED".to_string());
            break;
        }
        let item = inspect_single_dir_file_with_delimiter(path, options.delimiter, cancel)?;
        if item.healthy {
            healthy_files += 1;
        } else {
            unhealthy_files += 1;
        }
        total_bytes += item.byte_size;
        total_lines += item.line_count;
        emitter.maybe_emit(total_bytes, total_lines);
        items.push(item);
    }

    emitter.finish(total_bytes, total_lines);

    Ok(BoundedDirectoryInspectReport {
        report: DirectoryInspectReport {
            directory: dir_path.to_string_lossy().to_string(),
            total_files: items.len(),
            healthy_files,
            unhealthy_files,
            total_bytes,
            total_lines,
            items,
            elapsed_ms: started.elapsed().as_millis() as u64,
        },
        truncated,
        skipped_files,
        truncation_reason,
    })
}

fn inspect_single_dir_file(
    path: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<DirectoryInspectItem, InspectError> {
    inspect_single_dir_file_with_delimiter(path, None, cancel)
}

fn inspect_single_dir_file_with_delimiter(
    path: &Path,
    explicit_delimiter: Option<char>,
    cancel: Option<&AtomicBool>,
) -> Result<DirectoryInspectItem, InspectError> {
    if is_cancelled(cancel) {
        return Err(InspectError::Cancelled);
    }
    let sniff = sniff_file(path)?;
    let fallback_delim = match path.extension().and_then(|s| s.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("csv") => Some(','),
        Some(ext) if ext.eq_ignore_ascii_case("tsv") => Some('\t'),
        _ => None,
    };
    let options = FileInspectOptions {
        delimiter: explicit_delimiter
            .or(sniff.suggested_delimiter)
            .or(fallback_delim),
        csv_quoted: true,
        fixed_byte_width: if explicit_delimiter.is_some() {
            None
        } else {
            sniff.suggested_fixed_byte_width
        },
        max_issues: Some(10),
        skip_header_lines: 0,
        skip_footer_lines: 0,
    };
    let (report, _) = inspect_file_with_progress(path, &options, cancel, |_| {})?;
    Ok(DirectoryInspectItem {
        file_name: report.file_name,
        file_path: path.to_string_lossy().to_string(),
        byte_size: report.byte_size,
        line_count: report.line_count,
        invalid_utf8_lines: report.invalid_utf8_lines,
        format_mismatch_lines: report.format_mismatch_lines,
        has_utf8_bom: report.has_utf8_bom,
        line_ending: format!("{:?}", report.line_ending).to_uppercase(),
        healthy: report.healthy,
        sha256: report.sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn inspects_all_data_files_in_directory() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("a.csv"), "id,val\n1,10\n2,20\n").unwrap();
        std::fs::write(dir.path().join("b.csv"), "id,val\n1,10\n2,20,extra\n").unwrap();
        std::fs::write(dir.path().join("a.csv.chk"), "{}").unwrap();

        let report = inspect_directory_with_progress(dir.path(), None, |_| {}).unwrap();
        assert_eq!(report.total_files, 2);
        assert_eq!(report.healthy_files, 1);
        assert_eq!(report.unhealthy_files, 1);
    }

    #[test]
    fn bounded_directory_inspect_enforces_limits_and_path_jail() {
        use crate::path_guard::PathJail;

        let root = tempdir().unwrap();
        let allow = root.path().join("allow");
        let outside = root.path().join("outside");
        std::fs::create_dir_all(&allow).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        std::fs::write(allow.join("a.csv"), "id|val\n1|10\n").unwrap();
        std::fs::write(allow.join("b.csv"), "id|val\n2|20\n").unwrap();
        std::fs::write(allow.join("c.csv"), "id|val\n3|30\n").unwrap();

        let jail = PathJail::new(vec![allow.clone()], false).unwrap();
        let bounded = inspect_directory_bounded(
            &allow,
            &DirectoryInspectOptions {
                delimiter: Some('|'),
                max_files: 2,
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
        assert_eq!(bounded.report.total_files, 2);
        assert_eq!(
            bounded.truncation_reason.as_deref(),
            Some("MAX_FILES_REACHED")
        );

        #[cfg(unix)]
        {
            // 目录内的子目录符号链接应被平稳跳过，不中断整目录扫描
            let sub = allow.join("real_sub");
            std::fs::create_dir_all(&sub).unwrap();
            std::os::unix::fs::symlink(&sub, allow.join("sub_link")).unwrap();
            let ok_with_dir_link = inspect_directory_bounded(
                &allow,
                &DirectoryInspectOptions {
                    delimiter: Some('|'),
                    max_files: 10,
                    max_total_bytes: u64::MAX,
                    max_duration_ms: u64::MAX,
                },
                |p| jail.validate_file(p),
                None,
                |_| {},
            )
            .unwrap();
            assert_eq!(ok_with_dir_link.report.total_files, 3);

            let secret = outside.join("secret.csv");
            std::fs::write(&secret, "k,v\n1,2\n").unwrap();
            std::os::unix::fs::symlink(&secret, allow.join("escape.csv")).unwrap();

            let err = inspect_directory_bounded(
                &allow,
                &DirectoryInspectOptions::default(),
                |p| jail.validate_file(p),
                None,
                |_| {},
            )
            .unwrap_err();
            assert!(err.to_string().contains("越权"));
        }
    }
}
