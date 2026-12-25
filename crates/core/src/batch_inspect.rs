use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::inspect::{inspect_file_with_progress, FileInspectOptions, InspectError};
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::sniff::sniff_file;

/// 目录批量并发巡检的最大工作线程数上限（兼顾多核吞吐与磁盘 I/O 队列稳定性）。
const MAX_DIR_WORKERS: usize = 4;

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
            scope.spawn(move || loop {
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

fn inspect_single_dir_file(
    path: &Path,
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
        delimiter: sniff.suggested_delimiter.or(fallback_delim),
        csv_quoted: true,
        fixed_byte_width: sniff.suggested_fixed_byte_width,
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
}
