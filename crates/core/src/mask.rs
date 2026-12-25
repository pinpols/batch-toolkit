use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::atomic::AtomicOutputFile;
use sha2::{Digest, Sha256};

use crate::inspect::{join_delimited_fields, split_delimited_fields, InspectError};
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::sidecar::{generate_chk_file, SidecarError};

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

    let out_path = Path::new(&options.output_path);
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
        let mut fields = split_delimited_fields(&text, options.delimiter, options.csv_quoted);

        for rule in &options.rules {
            if let Some(cell) = fields.get_mut(rule.column_index) {
                if !cell.is_empty() {
                    *cell = apply_mask(cell, rule.strategy);
                    masked_cells += 1;
                }
            }
        }

        let out_line = join_delimited_fields(&fields, options.delimiter);
        writer
            .write_all(out_line.as_bytes())
            .map_err(|source| SidecarError::Io {
                path: options.output_path.clone(),
                source,
            })?;
        writer.write_all(b"\n").map_err(|source| SidecarError::Io {
            path: options.output_path.clone(),
            source,
        })?;
        emitter.maybe_emit(bytes_read, total_lines);
    }

    atomic_out.commit().map_err(|source| SidecarError::Io {
        path: options.output_path.clone(),
        source,
    })?;

    let chk_path = if options.generate_chk {
        let (p, _) = generate_chk_file(out_path, None)?;
        Some(p.display().to_string())
    } else {
        None
    };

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
}
