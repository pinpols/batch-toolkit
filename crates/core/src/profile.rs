use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{for_each_delimited_field, InspectError};
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::rules::{format_decimal_scaled, parse_decimal_scaled};

const IO_BUF_SIZE: usize = 256 * 1024;
/// 每列最多跟踪的不同枚举值上限（防止高基数列 OOM）。
const MAX_DISTINCT_TRACKED: usize = 512;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileOptions {
    pub delimiter: char,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    #[serde(default = "default_top_k")]
    pub top_k: usize,
}

fn default_true() -> bool {
    true
}

fn default_top_k() -> usize {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueFrequency {
    pub value: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnProfile {
    pub column_index: usize,
    pub name: String,
    pub non_empty_count: u64,
    pub empty_count: u64,
    pub empty_rate: f64,
    pub min_byte_len: usize,
    pub max_byte_len: usize,
    pub numeric_count: u64,
    pub numeric_min: Option<String>,
    pub numeric_max: Option<String>,
    pub numeric_sum: Option<String>,
    pub distinct_capped: bool,
    pub top_values: Vec<ValueFrequency>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileProfileReport {
    pub file_path: String,
    pub total_rows: u64,
    pub column_count: usize,
    pub columns: Vec<ColumnProfile>,
    pub elapsed_ms: u64,
}

struct ColAcc {
    name: String,
    non_empty: u64,
    empty: u64,
    min_len: usize,
    max_len: usize,
    numeric_count: u64,
    num_min: Option<i128>,
    num_max: Option<i128>,
    num_sum: i128,
    freq: HashMap<String, u64>,
    distinct_capped: bool,
}

impl ColAcc {
    fn new(name: String) -> Self {
        Self {
            name,
            non_empty: 0,
            empty: 0,
            min_len: usize::MAX,
            max_len: 0,
            numeric_count: 0,
            num_min: None,
            num_max: None,
            num_sum: 0,
            freq: HashMap::new(),
            distinct_capped: false,
        }
    }

    fn push(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.empty += 1;
            return;
        }
        self.non_empty += 1;
        let len = trimmed.len();
        if len < self.min_len {
            self.min_len = len;
        }
        if len > self.max_len {
            self.max_len = len;
        }
        if let Some(scaled) = parse_decimal_scaled(trimmed) {
            self.numeric_count += 1;
            self.num_sum = self.num_sum.saturating_add(scaled);
            self.num_min = Some(self.num_min.map_or(scaled, |m| m.min(scaled)));
            self.num_max = Some(self.num_max.map_or(scaled, |m| m.max(scaled)));
        }
        if let Some(cnt) = self.freq.get_mut(trimmed) {
            *cnt += 1;
        } else if self.freq.len() < MAX_DISTINCT_TRACKED {
            self.freq.insert(trimmed.to_string(), 1);
        } else {
            self.distinct_capped = true;
        }
    }
}

/// 单趟流式列级数据画像：统计空值率、字节长度范围、数值分布与高频枚举 Top-K。
pub fn profile_file_with_progress<F>(
    path: &Path,
    options: &ProfileOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<FileProfileReport, InspectError>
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

    let total_bytes = std::fs::metadata(path)
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();
    let mut reader = BufReader::with_capacity(
        IO_BUF_SIZE,
        File::open(path).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?,
    );
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    let mut accs: Vec<ColAcc> = Vec::new();
    let mut total_rows: u64 = 0;
    let mut line_no: u64 = 0;
    let mut bytes_read: u64 = 0;
    let mut raw_buf = Vec::with_capacity(4096);

    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let n = read_line_bounded(
            &mut reader,
            &mut raw_buf,
            DEFAULT_MAX_LINE_BYTES,
            path,
            cancel,
        )?;
        if n == 0 {
            break;
        }
        bytes_read += n as u64;
        line_no += 1;

        let trimmed = raw_buf
            .strip_suffix(b"\r\n")
            .or_else(|| raw_buf.strip_suffix(b"\n"))
            .unwrap_or(&raw_buf);
        let slice = if line_no == 1 {
            trimmed.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(trimmed)
        } else {
            trimmed
        };
        let decoded: std::borrow::Cow<'_, str> = if let Some(enc) = non_utf8_enc {
            enc.decode_without_bom_handling(slice).0
        } else {
            let Ok(text) = std::str::from_utf8(slice) else {
                continue;
            };
            std::borrow::Cow::Borrowed(text)
        };
        let text = decoded.as_ref();
        if text.trim().is_empty() {
            continue;
        }

        if line_no == 1 && options.has_header {
            for_each_delimited_field(text, options.delimiter, options.csv_quoted, |i, h| {
                let label = if h.trim().is_empty() {
                    format!("列 {i}")
                } else {
                    h.trim().to_string()
                };
                accs.push(ColAcc::new(label));
            });
            continue;
        }

        total_rows += 1;
        let mut seen_cols = 0usize;
        for_each_delimited_field(text, options.delimiter, options.csv_quoted, |idx, cell| {
            while accs.len() <= idx {
                accs.push(ColAcc::new(format!("列 {}", accs.len())));
            }
            accs[idx].push(cell);
            seen_cols = idx + 1;
        });
        // 补齐缺列行的空值统计
        for acc in accs.iter_mut().skip(seen_cols) {
            acc.push("");
        }

        emitter.maybe_emit(bytes_read, total_rows);
    }

    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);
    emitter.finish(bytes_read, total_rows);

    let top_k = options.top_k.clamp(1, 20);
    let columns = accs
        .into_iter()
        .enumerate()
        .map(|(column_index, acc)| {
            let total = acc.non_empty + acc.empty;
            let empty_rate = if total > 0 {
                ((acc.empty as f64 / total as f64) * 10000.0).round() / 100.0
            } else {
                0.0
            };
            let mut pairs: Vec<(String, u64)> = acc.freq.into_iter().collect();
            pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let top_values = pairs
                .into_iter()
                .take(top_k)
                .map(|(value, count)| ValueFrequency { value, count })
                .collect();

            ColumnProfile {
                column_index,
                name: acc.name,
                non_empty_count: acc.non_empty,
                empty_count: acc.empty,
                empty_rate,
                min_byte_len: if acc.min_len == usize::MAX {
                    0
                } else {
                    acc.min_len
                },
                max_byte_len: acc.max_len,
                numeric_count: acc.numeric_count,
                numeric_min: acc.num_min.map(format_decimal_scaled),
                numeric_max: acc.num_max.map(format_decimal_scaled),
                numeric_sum: if acc.numeric_count > 0 {
                    Some(format_decimal_scaled(acc.num_sum))
                } else {
                    None
                },
                distinct_capped: acc.distinct_capped,
                top_values,
            }
        })
        .collect::<Vec<_>>();

    Ok(FileProfileReport {
        file_path: path.to_string_lossy().to_string(),
        total_rows,
        column_count: columns.len(),
        columns,
        elapsed_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn profiles_columns_with_numeric_and_top_values() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("profile.csv");
        std::fs::write(
            &file,
            "id,status,amount\n1,PAID,10.50\n2,PAID,20.00\n3,,5.25\n",
        )
        .unwrap();

        let report = profile_file_with_progress(
            &file,
            &ProfileOptions {
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                top_k: 3,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_rows, 3);
        assert_eq!(report.column_count, 3);
        assert_eq!(report.columns[1].empty_count, 1);
        assert_eq!(report.columns[1].top_values[0].value, "PAID");
        assert_eq!(report.columns[2].numeric_sum.as_deref(), Some("35.75"));
    }

    #[test]
    fn profiles_gb18030_crlf_chinese_csv_cleanly() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("gbk_profile.csv");
        let (encoded, _, _) = encoding_rs::GB18030.encode(
            "交易号,姓名,手机号,金额,备注\r\nTX001,张三丰,13812345678,100.50,正常入账\r\nTX002,李四,13912345678,200.00,正常入账\r\n",
        );
        std::fs::write(&file, encoded).unwrap();

        let report = profile_file_with_progress(
            &file,
            &ProfileOptions {
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                top_k: 5,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_rows, 2);
        assert_eq!(report.column_count, 5);
        assert_eq!(report.columns[0].name, "交易号");
        assert_eq!(report.columns[1].name, "姓名");
        assert_eq!(report.columns[3].numeric_sum.as_deref(), Some("300.50"));
        assert_eq!(report.columns[4].top_values[0].value, "正常入账");
    }
}
