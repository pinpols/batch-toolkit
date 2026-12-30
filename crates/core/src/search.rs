use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::atomic::AtomicOutputFile;
use crate::bounded_read::{DEFAULT_MAX_LINE_BYTES, read_line_bounded};
use crate::inspect::{InspectError, split_delimited_fields};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{ProgressEmitter, TaskProgress, is_cancelled};

const DEFAULT_MAX_MATCHES: usize = 100;
const MAX_PREVIEW_CHARS: usize = 240;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSearchOptions {
    pub query: String,
    #[serde(default)]
    pub case_sensitive: bool,
    /// 可选列索引（0-based）；为空时在整行中搜索。
    pub column_index: Option<usize>,
    pub delimiter: Option<char>,
    #[serde(default = "default_csv_quoted")]
    pub csv_quoted: bool,
    pub max_matches: Option<usize>,
    /// 可选导出路径：将全部命中行流式写出到该文件。
    pub export_path: Option<String>,
}

fn default_csv_quoted() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatch {
    pub line_number: u64,
    pub byte_offset: u64,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSearchReport {
    pub file_name: String,
    pub scanned_lines: u64,
    pub total_matches: u64,
    pub elapsed_ms: u64,
    pub exported_path: Option<String>,
    pub matches: Vec<SearchMatch>,
}

/// 流式全文件检索（借鉴 klogg 二次索引思路，常驻内存 O(单行)），支持整行或指定列匹配与导出。
pub fn search_file_with_progress<F>(
    path: &Path,
    options: &FileSearchOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<FileSearchReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let detected = crate::encoding::detect_encoding(path)?;
    let non_utf8_enc = match detected.detected.as_str() {
        "GB18030" => Some(encoding_rs::GB18030),
        "GBK" => Some(encoding_rs::GBK),
        "WINDOWS-1252" => Some(encoding_rs::WINDOWS_1252),
        _ => None,
    };

    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let total_bytes = file
        .metadata()
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();

    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut exporter = match options
        .export_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(out_path) => {
            ensure_distinct_io_paths(&[path], &[Path::new(out_path)])?;
            let atomic = AtomicOutputFile::create(Path::new(out_path)).map_err(|source| {
                InspectError::Io {
                    path: out_path.to_string(),
                    source,
                }
            })?;
            Some((out_path.to_string(), atomic))
        }
        None => None,
    };

    let needle = if options.case_sensitive {
        options.query.clone()
    } else {
        options.query.to_lowercase()
    };
    let max_matches = options
        .max_matches
        .unwrap_or(DEFAULT_MAX_MATCHES)
        .clamp(1, 2000);

    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);
    let mut buf = Vec::with_capacity(4096);
    let mut byte_offset: u64 = 0;
    let mut line_number: u64 = 0;
    let mut total_matches: u64 = 0;
    let mut matches = Vec::new();

    loop {
        if line_number.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let line_start = byte_offset;
        let n = read_line_bounded(&mut reader, &mut buf, DEFAULT_MAX_LINE_BYTES, path, cancel)?;
        if n == 0 {
            break;
        }
        byte_offset += n as u64;
        line_number += 1;

        let trimmed = trim_crlf(&buf);
        let text: std::borrow::Cow<'_, str> = if let Some(enc) = non_utf8_enc {
            enc.decode_without_bom_handling(trimmed).0
        } else {
            String::from_utf8_lossy(trimmed)
        };
        let matched = if needle.is_empty() {
            false
        } else if let (Some(col_idx), Some(delim)) = (options.column_index, options.delimiter) {
            let fields = split_delimited_fields(&text, delim, options.csv_quoted);
            fields
                .get(col_idx)
                .is_some_and(|cell| contains_query(cell, &needle, options.case_sensitive))
        } else {
            contains_query(&text, &needle, options.case_sensitive)
        };

        if matched {
            total_matches += 1;
            if matches.len() < max_matches {
                matches.push(SearchMatch {
                    line_number,
                    byte_offset: line_start,
                    preview: truncate_chars(&text, MAX_PREVIEW_CHARS),
                });
            }
            if let Some((ref out_path, ref mut atomic)) = exporter {
                let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
                    path: out_path.clone(),
                    source,
                })?;
                writer.write_all(&buf).map_err(|source| InspectError::Io {
                    path: out_path.clone(),
                    source,
                })?;
            }
        }

        emitter.maybe_emit(byte_offset, line_number);
    }

    let exported_path = if let Some((out_path, atomic)) = exporter {
        atomic.commit().map_err(|source| InspectError::Io {
            path: out_path.clone(),
            source,
        })?;
        Some(out_path)
    } else {
        None
    };

    emitter.finish(byte_offset, line_number);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(byte_offset);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    Ok(FileSearchReport {
        file_name,
        scanned_lines: line_number,
        total_matches,
        elapsed_ms,
        exported_path,
        matches,
    })
}

fn contains_query(haystack: &str, needle: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        haystack.contains(needle)
    } else {
        haystack.to_lowercase().contains(needle)
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn trim_crlf(buf: &[u8]) -> &[u8] {
    let without_lf = buf.strip_suffix(b"\n").unwrap_or(buf);
    without_lf.strip_suffix(b"\r").unwrap_or(without_lf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn searches_by_column_and_exports_matching_lines() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("orders.csv");
        let export = dir.path().join("hits.csv");
        fs::write(
            &data,
            "id,name,status\n1,Alice,PAID\n2,Bob,FAILED\n3,Alicia,FAILED\n",
        )
        .unwrap();

        let report = search_file_with_progress(
            &data,
            &FileSearchOptions {
                query: "failed".to_string(),
                case_sensitive: false,
                column_index: Some(2),
                delimiter: Some(','),
                csv_quoted: true,
                max_matches: Some(10),
                export_path: Some(export.display().to_string()),
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_matches, 2);
        assert_eq!(report.matches[0].line_number, 3);
        assert_eq!(report.matches[1].line_number, 4);
        let exported = fs::read_to_string(&export).unwrap();
        assert_eq!(exported, "2,Bob,FAILED\n3,Alicia,FAILED\n");
    }

    #[test]
    fn rejects_export_path_same_as_source_without_truncating() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("orders.csv");
        let original = "id,name\n1,Alice\n2,Bob\n";
        fs::write(&data, original).unwrap();

        let err = search_file_with_progress(
            &data,
            &FileSearchOptions {
                query: "Alice".to_string(),
                case_sensitive: false,
                column_index: None,
                delimiter: None,
                csv_quoted: true,
                max_matches: Some(10),
                export_path: Some(data.display().to_string()),
            },
            None,
            |_| {},
        )
        .unwrap_err();

        assert!(err.to_string().contains("同一文件"));
        assert_eq!(fs::read_to_string(&data).unwrap(), original);
    }

    #[test]
    fn cancelling_export_preserves_existing_target_file() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("orders.csv");
        let export = dir.path().join("existing_hits.csv");
        fs::write(&data, "1,Alice\n2,Bob\n").unwrap();
        fs::write(&export, "PRESERVED_CONTENT\n").unwrap();

        let cancel = AtomicBool::new(true);
        let err = search_file_with_progress(
            &data,
            &FileSearchOptions {
                query: "Alice".to_string(),
                case_sensitive: false,
                column_index: None,
                delimiter: None,
                csv_quoted: true,
                max_matches: Some(10),
                export_path: Some(export.display().to_string()),
            },
            Some(&cancel),
            |_| {},
        )
        .unwrap_err();

        assert!(matches!(err, InspectError::Cancelled));
        assert_eq!(fs::read_to_string(&export).unwrap(), "PRESERVED_CONTENT\n");
    }

    #[test]
    fn searches_gb18030_chinese_csv_without_mojibake() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("gbk_orders.csv");
        let (encoded, _, _) = encoding_rs::GB18030.encode(
            "交易号,姓名,手机号,金额,备注\r\nTX001,张三丰,13812345678,100.50,正常入账\r\nTX002,李四,13912345678,200.00,退款\r\n",
        );
        fs::write(&data, encoded).unwrap();

        let by_cn = search_file_with_progress(
            &data,
            &FileSearchOptions {
                query: "张三丰".to_string(),
                case_sensitive: false,
                column_index: None,
                delimiter: None,
                csv_quoted: true,
                max_matches: Some(10),
                export_path: None,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(by_cn.total_matches, 1);
        assert_eq!(by_cn.matches[0].line_number, 2);
        assert!(by_cn.matches[0].preview.contains("张三丰"));
        assert!(by_cn.matches[0].preview.contains("正常入账"));
        assert!(!by_cn.matches[0].preview.contains('\u{FFFD}'));

        let by_id = search_file_with_progress(
            &data,
            &FileSearchOptions {
                query: "TX001".to_string(),
                case_sensitive: false,
                column_index: Some(0),
                delimiter: Some(','),
                csv_quoted: true,
                max_matches: Some(10),
                export_path: None,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(by_id.total_matches, 1);
        assert!(by_id.matches[0].preview.contains("张三丰"));
        assert!(!by_id.matches[0].preview.contains('\u{FFFD}'));
    }
}
