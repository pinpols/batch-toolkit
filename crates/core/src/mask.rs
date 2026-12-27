use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::atomic::{AtomicOutputFile, OutputTransaction};
use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{for_each_delimited_field, write_delimited_field, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::sidecar::{stage_chk_for_staged_file, ChkGenerateOptions, SidecarError};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MaskStrategy {
    Phone,
    IdCard,
    BankCard,
    Name,
    Email,
    HashSha256,
    Redact,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnMaskRule {
    pub column_index: usize,
    pub strategy: MaskStrategy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskOptions {
    pub output_path: String,
    pub delimiter: char,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    pub rules: Vec<ColumnMaskRule>,
    #[serde(default)]
    pub generate_chk: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskReport {
    pub output_path: String,
    pub chk_path: Option<String>,
    pub total_lines: u64,
    pub masked_cells: u64,
    pub elapsed_ms: u64,
}

/// 按列规则对大文件执行离线流式敏感字段脱敏（数据不出本机）。
pub fn mask_file_with_progress<F>(
    path: &Path,
    options: &MaskOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<MaskReport, SidecarError>
where
    F: FnMut(TaskProgress),
{
    let out_path = Path::new(&options.output_path);
    let chk_target = std::path::PathBuf::from(format!("{}.chk", out_path.display()));
    if options.generate_chk {
        ensure_distinct_io_paths(&[path], &[out_path, chk_target.as_path()])
            .map_err(SidecarError::Inspect)?;
    } else {
        ensure_distinct_io_paths(&[path], &[out_path]).map_err(SidecarError::Inspect)?;
    }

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
    let mut atomic_out = AtomicOutputFile::create(out_path).map_err(|source| SidecarError::Io {
        path: options.output_path.clone(),
        source,
    })?;
    let writer = atomic_out.writer_mut().map_err(|source| SidecarError::Io {
        path: options.output_path.clone(),
        source,
    })?;

    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);
    let mut buf = Vec::with_capacity(4096);
    let mut bytes_read: u64 = 0;
    let mut total_lines: u64 = 0;
    let mut masked_cells: u64 = 0;

    loop {
        if total_lines.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(SidecarError::Inspect(InspectError::Cancelled));
        }
        let n = read_line_bounded(&mut reader, &mut buf, DEFAULT_MAX_LINE_BYTES, path, cancel)
            .map_err(SidecarError::Inspect)?;
        if n == 0 {
            break;
        }
        bytes_read += n as u64;
        total_lines += 1;

        if options.has_header && total_lines == 1 {
            writer.write_all(&buf).map_err(|source| SidecarError::Io {
                path: options.output_path.clone(),
                source,
            })?;
            continue;
        }

        let trimmed = trim_crlf(&buf);
        let text = String::from_utf8_lossy(trimmed);
        let mut delim_buf = [0u8; 4];
        let delim_bytes = options.delimiter.encode_utf8(&mut delim_buf).as_bytes();
        let mut write_err: Option<std::io::Error> = None;

        for_each_delimited_field(&text, options.delimiter, options.csv_quoted, |idx, cell| {
            if write_err.is_some() {
                return;
            }
            if idx > 0 {
                if let Err(e) = writer.write_all(delim_bytes) {
                    write_err = Some(e);
                    return;
                }
            }
            if !cell.is_empty() {
                if let Some(rule) = options.rules.iter().find(|r| r.column_index == idx) {
                    let masked = apply_mask(cell, rule.strategy);
                    masked_cells += 1;
                    if let Err(e) = write_delimited_field(writer, &masked, options.delimiter) {
                        write_err = Some(e);
                    }
                    return;
                }
            }
            if let Err(e) = write_delimited_field(writer, cell, options.delimiter) {
                write_err = Some(e);
            }
        });
        if let Some(source) = write_err {
            return Err(SidecarError::Io {
                path: options.output_path.clone(),
                source,
            });
        }
        writer.write_all(b"\n").map_err(|source| SidecarError::Io {
            path: options.output_path.clone(),
            source,
        })?;
        emitter.maybe_emit(bytes_read, total_lines);
    }

    let staged_out = atomic_out
        .finish_staged()
        .map_err(|source| SidecarError::Io {
            path: options.output_path.clone(),
            source,
        })?;
    let mut tx_files = vec![staged_out];
    let chk_path = if options.generate_chk {
        let (staged_chk, _) =
            stage_chk_for_staged_file(&tx_files[0], &ChkGenerateOptions::default(), cancel)?;
        let p = staged_chk.target_path().display().to_string();
        tx_files.push(staged_chk);
        Some(p)
    } else {
        None
    };
    OutputTransaction::commit(&[path], tx_files).map_err(SidecarError::Inspect)?;

    emitter.finish(bytes_read, total_lines);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);

    Ok(MaskReport {
        output_path: options.output_path.clone(),
        chk_path,
        total_lines,
        masked_cells,
        elapsed_ms,
    })
}

pub fn apply_mask(value: &str, strategy: MaskStrategy) -> String {
    // 手机号、身份证、银行卡等 99% 场景为纯 ASCII，直接走字节切片避免 Vec<char> 分配
    if value.is_ascii() {
        let len = value.len();
        return match strategy {
            MaskStrategy::Phone => {
                if len >= 7 {
                    format!("{}****{}", &value[..3], &value[len - 4..])
                } else {
                    "***".to_string()
                }
            }
            MaskStrategy::IdCard => {
                if len >= 10 {
                    format!("{}**********{}", &value[..6], &value[len - 4..])
                } else {
                    "***".to_string()
                }
            }
            MaskStrategy::BankCard => {
                if len >= 8 {
                    format!("{} **** **** {}", &value[..4], &value[len - 4..])
                } else {
                    "****".to_string()
                }
            }
            MaskStrategy::Name => {
                if len <= 1 {
                    "*".to_string()
                } else {
                    let mut out = String::with_capacity(len);
                    out.push_str(&value[..1]);
                    for _ in 1..len {
                        out.push('*');
                    }
                    out
                }
            }
            MaskStrategy::Email => {
                if let Some(at_pos) = value.find('@') {
                    let prefix = &value[..at_pos.min(1)];
                    format!("{prefix}***{}", &value[at_pos..])
                } else {
                    "***".to_string()
                }
            }
            MaskStrategy::HashSha256 => {
                let digest = Sha256::digest(value.as_bytes());
                digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
            }
            MaskStrategy::Redact => "***".to_string(),
        };
    }

    let chars: Vec<char> = value.chars().collect();
    let len = chars.len();
    match strategy {
        MaskStrategy::Phone => {
            if len >= 7 {
                let head: String = chars[..3].iter().collect();
                let tail: String = chars[len - 4..].iter().collect();
                format!("{head}****{tail}")
            } else {
                "***".to_string()
            }
        }
        MaskStrategy::IdCard => {
            if len >= 10 {
                let head: String = chars[..4].iter().collect();
                let tail: String = chars[len - 4..].iter().collect();
                format!("{head}**********{tail}")
            } else {
                "***".to_string()
            }
        }
        MaskStrategy::BankCard => {
            if len >= 8 {
                let head: String = chars[..4].iter().collect();
                let tail: String = chars[len - 4..].iter().collect();
                format!("{head} **** **** {tail}")
            } else {
                "****".to_string()
            }
        }
        MaskStrategy::Name => {
            if len <= 1 {
                "*".to_string()
            } else {
                let first = chars[0];
                let stars: String = std::iter::repeat_n('*', len - 1).collect();
                format!("{first}{stars}")
            }
        }
        MaskStrategy::Email => {
            if let Some((local, domain)) = value.split_once('@') {
                let prefix: String = local.chars().take(1).collect();
                format!("{prefix}***@{domain}")
            } else {
                "***".to_string()
            }
        }
        MaskStrategy::HashSha256 => {
            let digest = Sha256::digest(value.as_bytes());
            digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
        }
        MaskStrategy::Redact => "***".to_string(),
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
    fn masks_sensitive_columns_and_preserves_header() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("users.csv");
        let out = dir.path().join("users.masked.csv");
        fs::write(
            &src,
            "name,phone,card,email\n张三,13812345678,6222021234567890,alice@example.com\n",
        )
        .unwrap();

        let report = mask_file_with_progress(
            &src,
            &MaskOptions {
                output_path: out.display().to_string(),
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                rules: vec![
                    ColumnMaskRule {
                        column_index: 0,
                        strategy: MaskStrategy::Name,
                    },
                    ColumnMaskRule {
                        column_index: 1,
                        strategy: MaskStrategy::Phone,
                    },
                    ColumnMaskRule {
                        column_index: 2,
                        strategy: MaskStrategy::BankCard,
                    },
                    ColumnMaskRule {
                        column_index: 3,
                        strategy: MaskStrategy::Email,
                    },
                ],
                generate_chk: true,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.masked_cells, 4);
        assert!(report.chk_path.is_some());
        let masked = fs::read_to_string(&out).unwrap();
        assert!(masked.contains("张*,138****5678,6222 **** **** 7890,a***@example.com"));
    }

    #[test]
    fn masks_first_row_when_has_header_is_false() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("phones_no_header.csv");
        let out = dir.path().join("phones_masked.csv");
        fs::write(&src, "13800000000\n13900000000\n").unwrap();

        let report = mask_file_with_progress(
            &src,
            &MaskOptions {
                output_path: out.display().to_string(),
                delimiter: ',',
                csv_quoted: true,
                has_header: false,
                rules: vec![ColumnMaskRule {
                    column_index: 0,
                    strategy: MaskStrategy::Phone,
                }],
                generate_chk: false,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_lines, 2);
        assert_eq!(report.masked_cells, 2);
        let masked = fs::read_to_string(&out).unwrap();
        assert_eq!(masked, "138****0000\n139****0000\n");
    }

    #[test]
    fn handles_missing_column_and_empty_rules_without_losing_rows() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("short.csv");
        let out = dir.path().join("short_out.csv");
        fs::write(&src, "a,b\n1,2\n").unwrap();

        let report = mask_file_with_progress(
            &src,
            &MaskOptions {
                output_path: out.display().to_string(),
                delimiter: ',',
                csv_quoted: true,
                has_header: false,
                rules: vec![ColumnMaskRule {
                    column_index: 9,
                    strategy: MaskStrategy::Phone,
                }],
                generate_chk: false,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_lines, 2);
        assert_eq!(report.masked_cells, 0);
        assert_eq!(fs::read_to_string(&out).unwrap(), "a,b\n1,2\n");
    }

    #[test]
    fn rejects_derived_chk_colliding_with_input_file() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("out.csv.chk");
        let out = dir.path().join("out.csv");
        let original = "1,13800000000\n";
        fs::write(&src, original).unwrap();

        let err = mask_file_with_progress(
            &src,
            &MaskOptions {
                output_path: out.display().to_string(),
                delimiter: ',',
                csv_quoted: true,
                has_header: false,
                rules: vec![ColumnMaskRule {
                    column_index: 1,
                    strategy: MaskStrategy::Phone,
                }],
                generate_chk: true,
            },
            None,
            |_| {},
        )
        .unwrap_err();

        assert!(err.to_string().contains("同一文件"));
        assert_eq!(fs::read_to_string(&src).unwrap(), original);
        assert!(!out.exists());
    }
}
