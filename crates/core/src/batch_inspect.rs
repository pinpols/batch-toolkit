use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::inspect::{inspect_file_with_progress, FileInspectOptions, InspectError};
use crate::progress::{is_cancelled, TaskProgress};
use crate::sniff::sniff_file;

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
    mut on_progress: F,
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

    let mut items = Vec::with_capacity(files.len());
    let mut healthy_files = 0usize;
    let mut unhealthy_files = 0usize;
    let mut total_bytes: u64 = 0;
    let mut total_lines: u64 = 0;

    for path in files {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let sniff = sniff_file(&path)?;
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
        let (report, _) = inspect_file_with_progress(&path, &options, cancel, &mut on_progress)?;
        if report.healthy {
            healthy_files += 1;
        } else {
            unhealthy_files += 1;
        }
        total_bytes += report.byte_size;
        total_lines += report.line_count;

        items.push(DirectoryInspectItem {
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
        });
    }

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
