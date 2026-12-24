use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

const DEFAULT_MAX_ISSUES: usize = 50;

#[derive(Debug, Error)]
pub enum InspectError {
    #[error("无法读取文件 {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInspectOptions {
    /// 可选分隔符（例如 `,`、`|`、`\t`），设置后会校验每行列数与首行是否一致。
    pub delimiter: Option<char>,
    /// 可选定长行字节宽度（不含换行符），设置后会校验每行字节长度。
    pub fixed_byte_width: Option<usize>,
    /// 最多记录多少条异常行样例（默认 50，避免大文件返回体过大）。
    pub max_issues: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LineIssue {
    pub line_number: u64,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInspectReport {
    pub file_name: String,
    pub byte_size: u64,
    pub line_count: u64,
    pub sha256: String,
    pub invalid_utf8_lines: u64,
    pub format_mismatch_lines: u64,
    pub expected_columns: Option<usize>,
    pub issues: Vec<LineIssue>,
    pub healthy: bool,
}

/// 流式扫描任意大小的文件，常驻内存 O(单行大小)，输出 SHA-256、行数与编码/格式异常定位。
pub fn inspect_file(
    path: &Path,
    options: &FileInspectOptions,
) -> Result<FileInspectReport, InspectError> {
    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = Vec::with_capacity(4096);

    let max_issues = options.max_issues.unwrap_or(DEFAULT_MAX_ISSUES);
    let mut byte_size: u64 = 0;
    let mut line_count: u64 = 0;
    let mut invalid_utf8_lines: u64 = 0;
    let mut format_mismatch_lines: u64 = 0;
    let mut expected_columns: Option<usize> = None;
    let mut issues = Vec::new();

    loop {
        buf.clear();
        let n = reader
            .read_until(b'\n', &mut buf)
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
        if n == 0 {
            break;
        }
        byte_size += n as u64;
        line_count += 1;
        hasher.update(&buf);

        let content_bytes = trim_line_ending(&buf);
        if let Some(expected_width) = options.fixed_byte_width {
            if content_bytes.len() != expected_width {
                format_mismatch_lines += 1;
                if issues.len() < max_issues {
                    issues.push(LineIssue {
                        line_number: line_count,
                        kind: "FIXED_WIDTH_MISMATCH".to_string(),
                        detail: format!(
                            "期望 {} 字节，实际 {} 字节",
                            expected_width,
                            content_bytes.len()
                        ),
                    });
                }
            }
        }

        match std::str::from_utf8(content_bytes) {
            Ok(text) => {
                if let Some(delim) = options.delimiter {
                    let cols = text.split(delim).count();
                    let expected = *expected_columns.get_or_insert(cols);
                    if cols != expected {
                        format_mismatch_lines += 1;
                        if issues.len() < max_issues {
                            issues.push(LineIssue {
                                line_number: line_count,
                                kind: "COLUMN_COUNT_MISMATCH".to_string(),
                                detail: format!("期望 {} 列，实际 {} 列", expected, cols),
                            });
                        }
                    }
                }
            }
            Err(err) => {
                invalid_utf8_lines += 1;
                if issues.len() < max_issues {
                    issues.push(LineIssue {
                        line_number: line_count,
                        kind: "INVALID_UTF8".to_string(),
                        detail: format!("偏移 {} 处包含非法 UTF-8 字节", err.valid_up_to()),
                    });
                }
            }
        }
    }

    let digest = hasher.finalize();
    let sha256 = format!("{:x}", digest);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    Ok(FileInspectReport {
        file_name,
        byte_size,
        line_count,
        sha256,
        invalid_utf8_lines,
        format_mismatch_lines,
        expected_columns,
        issues,
        healthy: invalid_utf8_lines == 0 && format_mismatch_lines == 0,
    })
}

fn trim_line_ending(bytes: &[u8]) -> &[u8] {
    let without_lf = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    without_lf.strip_suffix(b"\r").unwrap_or(without_lf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn inspects_csv_and_detects_bad_columns_and_utf8() {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(b"id,name,amount\n1,alice,100\n2,bob\n")
            .unwrap();
        tmp.write_all(&[b'3', b',', 0xff, 0xfe, b',', b'5', b'\n'])
            .unwrap();
        tmp.flush().unwrap();

        let report = inspect_file(
            tmp.path(),
            &FileInspectOptions {
                delimiter: Some(','),
                fixed_byte_width: None,
                max_issues: Some(10),
            },
        )
        .unwrap();

        assert_eq!(report.line_count, 4);
        assert_eq!(report.expected_columns, Some(3));
        assert_eq!(report.format_mismatch_lines, 1);
        assert_eq!(report.invalid_utf8_lines, 1);
        assert!(!report.healthy);
        assert_eq!(report.issues.len(), 2);
        assert_eq!(report.issues[0].line_number, 3);
        assert_eq!(report.issues[1].line_number, 4);
    }
}
