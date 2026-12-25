use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::atomic::AtomicOutputFile;

use crate::inspect::InspectError;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::sidecar::{generate_chk_file, SidecarError};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MockFormat {
    Csv,
    FixedWidth,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MockGenerateOptions {
    pub output_path: String,
    pub format: MockFormat,
    pub row_count: u64,
    #[serde(default = "default_delimiter")]
    pub delimiter: char,
    /// 可选坏行注入间隔（例如每 1000 行注入 1 条缺列或非法 UTF-8 坏行；0 表示不注入）。
    #[serde(default)]
    pub bad_row_every: u64,
    /// 是否自动生成对齐 `batch-platform` 的 `.chk` 文件。
    #[serde(default = "default_true")]
    pub generate_chk: bool,
}

fn default_delimiter() -> char {
    ','
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MockGenerateReport {
    pub output_path: String,
    pub chk_path: Option<String>,
    pub total_lines: u64,
    pub injected_bad_lines: u64,
    pub byte_size: u64,
    pub elapsed_ms: u64,
}

/// 秒级流式生成仿真大文件（CSV 或定长），支持可控坏行注入与自动附带合规 `.chk`。
pub fn generate_mock_file_with_progress<F>(
    options: &MockGenerateOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<MockGenerateReport, SidecarError>
where
    F: FnMut(TaskProgress),
{
    let out_path = Path::new(&options.output_path);
    let mut atomic_out = AtomicOutputFile::create(out_path).map_err(|source| SidecarError::Io {
        path: options.output_path.clone(),
        source,
    })?;
    let writer = atomic_out.writer_mut().map_err(|source| SidecarError::Io {
        path: options.output_path.clone(),
        source,
    })?;

    let est_bytes = options.row_count.saturating_mul(64);
    let mut emitter = ProgressEmitter::new(est_bytes, on_progress);
    let mut byte_size: u64 = 0;
    let mut total_lines: u64 = 0;
    let mut injected_bad_lines: u64 = 0;

    if options.format == MockFormat::Csv {
        let d = options.delimiter;
        let header = format!("order_id{d}biz_date{d}account_no{d}amount{d}status\n");
        writer
            .write_all(header.as_bytes())
            .map_err(|source| SidecarError::Io {
                path: options.output_path.clone(),
                source,
            })?;
        byte_size += header.len() as u64;
        total_lines += 1;
    }

    for i in 1..=options.row_count {
        if i.is_multiple_of(1024) && is_cancelled(cancel) {
            return Err(SidecarError::Inspect(InspectError::Cancelled));
        }
        let inject_bad = options.bad_row_every > 0 && i.is_multiple_of(options.bad_row_every);
        let written = match options.format {
            MockFormat::Csv => {
                let d = options.delimiter;
                if inject_bad {
                    injected_bad_lines += 1;
                    // 交替注入缺列坏行与非法 UTF-8 坏行
                    if injected_bad_lines.is_multiple_of(2) {
                        let mut bad = format!("ORD{i:010}{d}2026-12-24{d}").into_bytes();
                        bad.extend_from_slice(&[0xFF, 0xFE]);
                        bad.extend_from_slice(format!("{d}100.00{d}BAD\n").as_bytes());
                        writer.write_all(&bad).map_err(|source| SidecarError::Io {
                            path: options.output_path.clone(),
                            source,
                        })?;
                        bad.len() as u64
                    } else {
                        let bad = format!("ORD{i:010}{d}2026-12-24{d}MISSING_COLS\n");
                        writer
                            .write_all(bad.as_bytes())
                            .map_err(|source| SidecarError::Io {
                                path: options.output_path.clone(),
                                source,
                            })?;
                        bad.len() as u64
                    }
                } else {
                    let cents = (i % 100_000) * 17 + 99;
                    let status = if i.is_multiple_of(7) {
                        "PENDING"
                    } else {
                        "SETTLED"
                    };
                    let line = format!(
                        "ORD{i:010}{d}2026-12-24{d}622202{:010}{d}{}.{:02}{d}{status}\n",
                        i % 10_000_000_000,
                        cents / 100,
                        cents % 100,
                    );
                    writer
                        .write_all(line.as_bytes())
                        .map_err(|source| SidecarError::Io {
                            path: options.output_path.clone(),
                            source,
                        })?;
                    line.len() as u64
                }
            }
            MockFormat::FixedWidth => {
                if inject_bad {
                    injected_bad_lines += 1;
                    let bad = format!("ORD{i:010}SHORT\n");
                    writer
                        .write_all(bad.as_bytes())
                        .map_err(|source| SidecarError::Io {
                            path: options.output_path.clone(),
                            source,
                        })?;
                    bad.len() as u64
                } else {
                    // 固定 48 字节行宽
                    let line = format!(
                        "ORD{i:010}20261224622202{:010}{:010}OK\n",
                        i % 10_000_000_000,
                        (i % 100_000) * 100,
                    );
                    writer
                        .write_all(line.as_bytes())
                        .map_err(|source| SidecarError::Io {
                            path: options.output_path.clone(),
                            source,
                        })?;
                    line.len() as u64
                }
            }
        };

        byte_size += written;
        total_lines += 1;
        emitter.maybe_emit(byte_size, total_lines);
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

    emitter.finish(byte_size, total_lines);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(byte_size);

    Ok(MockGenerateReport {
        output_path: options.output_path.clone(),
        chk_path,
        total_lines,
        injected_bad_lines,
        byte_size,
        elapsed_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::{inspect_file, FileInspectOptions};
    use crate::sidecar::verify_chk_file;
    use tempfile::tempdir;

    #[test]
    fn generates_mock_csv_with_bad_rows_and_valid_chk() {
        let dir = tempdir().unwrap();
        let out = dir.path().join("mock.csv");
        let report = generate_mock_file_with_progress(
            &MockGenerateOptions {
                output_path: out.display().to_string(),
                format: MockFormat::Csv,
                row_count: 100,
                delimiter: ',',
                bad_row_every: 25,
                generate_chk: true,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_lines, 101);
        assert_eq!(report.injected_bad_lines, 4);
        assert!(report.chk_path.is_some());

        let chk = verify_chk_file(&out, None).unwrap();
        assert!(chk.valid);

        let inspected = inspect_file(
            &out,
            &FileInspectOptions {
                delimiter: Some(','),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!inspected.healthy);
        assert_eq!(inspected.format_mismatch_lines, 2);
        assert_eq!(inspected.invalid_utf8_lines, 2);
    }
}
