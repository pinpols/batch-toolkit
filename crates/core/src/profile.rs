use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ai_context::{detect_header_mask_strategy, is_credential_header, truncate_utf8_bytes};
use crate::bounded_read::{DEFAULT_MAX_LINE_BYTES, read_line_bounded};
use crate::inspect::{InspectError, for_each_delimited_field};
use crate::mask::MaskStrategy;
use crate::progress::{ProgressEmitter, TaskProgress, is_cancelled};
use crate::rules::{format_decimal_scaled, parse_decimal_scaled};

const IO_BUF_SIZE: usize = 256 * 1024;
/// 数据画像最多跟踪的列数硬上限（防止 70,000+ 列超宽 CSV 导致 RSS 飙升）。
pub const MAX_PROFILE_COLUMNS: usize = 1024;
/// 表头列名最大保留字节数（防止超长表头撑爆内存）。
const MAX_PROFILE_HEADER_BYTES: usize = 256;
/// 每列最多跟踪的不同枚举值上限（防止高基数列 OOM）。
const MAX_DISTINCT_TRACKED: usize = 512;
/// 单个参与 Top-K 频率跟踪的单元格最大字节数（超过则跳过堆拷贝并标记 `distinct_capped`）。
const MAX_TRACKED_VALUE_BYTES: usize = 256;
/// 全部列累计 Top-K 枚举频率表总内存预算（4 MiB，防止多列大字段撑爆 RSS）。
const MAX_PROFILE_DISTINCT_BYTES: usize = 4 * 1024 * 1024;
/// 每条频率记录估算堆开销（含 HashMap 桶与 String 元数据）。
const DISTINCT_ENTRY_OVERHEAD_BYTES: usize = 64;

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
    /// 内部 O(1) 流式敏感形态标记（零堆拷贝；不序列化到外部 DTO），供 `ai_context` 在 `top_k == 0` 时仍能抑制敏感列数值统计。
    #[serde(skip)]
    pub has_sensitive_pattern: bool,
    /// 内部表头分类标记（基于未截断完整原始表头计算；不序列化到外部 DTO），防止 >256 B 的 `..._password` 表头截断后绕过脱敏。
    #[serde(skip)]
    pub is_credential_header: bool,
    /// 内部表头脱敏策略（基于未截断完整原始表头计算；不序列化到外部 DTO）。
    #[serde(skip)]
    pub header_mask_strategy: Option<MaskStrategy>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileProfileReport {
    pub file_path: String,
    pub total_rows: u64,
    pub column_count: usize,
    pub columns: Vec<ColumnProfile>,
    pub elapsed_ms: u64,
    /// 超出 `MAX_PROFILE_COLUMNS` 被省略的列数（供前端与 MCP 明确识别截断状态，严禁静默导出残缺模板）。
    #[serde(default)]
    pub omitted_columns: usize,
    /// 超过 `MAX_PROFILE_HEADER_BYTES`（256 字节）被确定性哈希截断的表头列数。
    #[serde(default)]
    pub truncated_headers: usize,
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
    has_sensitive_pattern: bool,
    is_credential_header: bool,
    header_mask_strategy: Option<MaskStrategy>,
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
            has_sensitive_pattern: false,
            is_credential_header: false,
            header_mask_strategy: None,
        }
    }

    fn push(&mut self, raw: &str, track_top_k: bool, global_distinct_bytes: &mut usize) {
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
        if !self.has_sensitive_pattern && looks_like_sensitive_cell_fast(trimmed) {
            self.has_sensitive_pattern = true;
        }
        if !track_top_k {
            return;
        }
        if len > MAX_TRACKED_VALUE_BYTES {
            self.distinct_capped = true;
            return;
        }
        if let Some(cnt) = self.freq.get_mut(trimmed) {
            *cnt += 1;
        } else {
            let entry_cost = len.saturating_add(DISTINCT_ENTRY_OVERHEAD_BYTES);
            if self.freq.len() < MAX_DISTINCT_TRACKED
                && global_distinct_bytes.saturating_add(entry_cost) <= MAX_PROFILE_DISTINCT_BYTES
            {
                *global_distinct_bytes = global_distinct_bytes.saturating_add(entry_cost);
                self.freq.insert(trimmed.to_string(), 1);
            } else {
                self.distinct_capped = true;
            }
        }
    }
}

/// 零堆分配 O(1) 快速敏感单元格识别（用于 `top_k == 0` 场景下仍能抑制敏感标识符列的数值极值/总和）。
fn looks_like_sensitive_cell_fast(val: &str) -> bool {
    let b = val.as_bytes();
    if b.len() < 7 || b.len() > 256 {
        return false;
    }
    // 1. 18 位中国身份证（含末尾 X/x）
    if b.len() == 18
        && (b'1'..=b'9').contains(&b[0])
        && b[..17].iter().all(u8::is_ascii_digit)
        && (b[17].is_ascii_digit() || matches!(b[17], b'X' | b'x'))
        && (&b[6..8] == b"19" || &b[6..8] == b"20")
    {
        return true;
    }
    // 2. 11 位中国大陆手机号或 +86 前缀手机号
    let phone_slice = val
        .strip_prefix("+86")
        .map(str::trim)
        .unwrap_or(val)
        .as_bytes();
    if phone_slice.len() == 11
        && phone_slice[0] == b'1'
        && (b'3'..=b'9').contains(&phone_slice[1])
        && phone_slice.iter().all(u8::is_ascii_digit)
    {
        return true;
    }
    // 3. 16~19 位纯数字银行卡号
    if (16..=19).contains(&b.len()) && b.iter().all(u8::is_ascii_digit) {
        return true;
    }
    // 4. 邮箱形态
    if let Some(at) = val.find('@')
        && at > 0
        && val[at + 1..].contains('.')
        && !val.contains(' ')
    {
        return true;
    }
    // 5. 常见密钥前缀
    val.starts_with("sk-")
        || val.starts_with("sk_")
        || val.starts_with("ak-")
        || val.starts_with("AKIA")
        || val.starts_with("ghp_")
        || val.starts_with("eyJ")
        || val.starts_with("Bearer ")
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
    let track_top_k = options.top_k > 0;
    let mut global_distinct_bytes: usize = 0;
    let mut observed_max_columns: usize = 0;
    let mut truncated_headers: usize = 0;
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
            let mut header_cols = 0usize;
            for_each_delimited_field(text, options.delimiter, options.csv_quoted, |i, h| {
                header_cols = i + 1;
                if i >= MAX_PROFILE_COLUMNS {
                    return;
                }
                let t = h.trim();
                // 必须在截断展示名之前，先基于完整未截断表头完成凭据/PII 分类
                let cred_flag = is_credential_header(t);
                let mask_strat = detect_header_mask_strategy(t);
                let label = if t.is_empty() {
                    format!("列 {i}")
                } else if t.len() <= MAX_PROFILE_HEADER_BYTES {
                    t.to_string()
                } else {
                    truncated_headers += 1;
                    truncate_header_with_hash_disambiguation(t, MAX_PROFILE_HEADER_BYTES)
                };
                let mut acc = ColAcc::new(label);
                acc.is_credential_header = cred_flag;
                acc.header_mask_strategy = mask_strat;
                accs.push(acc);
            });
            observed_max_columns = observed_max_columns.max(header_cols);
            continue;
        }

        let prior_rows = total_rows;
        total_rows += 1;
        let mut row_cols = 0usize;
        for_each_delimited_field(text, options.delimiter, options.csv_quoted, |idx, cell| {
            row_cols = idx + 1;
            if idx >= MAX_PROFILE_COLUMNS {
                return;
            }
            while accs.len() <= idx {
                // 参差行新出现的列必须回填此前全部数据行的空值计数，确保 empty_count + non_empty_count == total_rows
                let mut new_acc = ColAcc::new(format!("列 {}", accs.len()));
                new_acc.empty = prior_rows;
                accs.push(new_acc);
            }
            accs[idx].push(cell, track_top_k, &mut global_distinct_bytes);
        });
        observed_max_columns = observed_max_columns.max(row_cols);
        // 补齐缺列行的空值统计
        let filled_cols = row_cols.min(accs.len());
        for acc in accs.iter_mut().skip(filled_cols) {
            acc.push("", track_top_k, &mut global_distinct_bytes);
        }

        emitter.maybe_emit(bytes_read, total_rows);
    }

    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);
    emitter.finish(bytes_read, total_rows);

    let top_k = options.top_k.min(20);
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
            let top_values = if top_k == 0 {
                Vec::new()
            } else {
                let mut pairs: Vec<(String, u64)> = acc.freq.into_iter().collect();
                pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                pairs
                    .into_iter()
                    .take(top_k)
                    .map(|(value, count)| ValueFrequency { value, count })
                    .collect()
            };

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
                has_sensitive_pattern: acc.has_sensitive_pattern,
                is_credential_header: acc.is_credential_header,
                header_mask_strategy: acc.header_mask_strategy,
            }
        })
        .collect::<Vec<_>>();

    let omitted_columns = observed_max_columns.saturating_sub(columns.len());
    let column_count = observed_max_columns.max(columns.len());

    Ok(FileProfileReport {
        file_path: path.to_string_lossy().to_string(),
        total_rows,
        column_count,
        columns,
        elapsed_ms,
        omitted_columns,
        truncated_headers,
    })
}

/// 超过上限的超长表头采用 `前缀 + …#<8位SHA-256>` 确定性截断，保证字节长度 `<= max_bytes` 且共享前缀的不同列绝不碰撞。
fn truncate_header_with_hash_disambiguation(raw: &str, max_bytes: usize) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    let suffix = format!(
        "…#{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    );
    let prefix_budget = max_bytes.saturating_sub(suffix.len());
    let prefix = truncate_utf8_bytes(raw, prefix_budget);
    format!("{prefix}{suffix}")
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

    #[test]
    fn profile_top_k_zero_skips_frequency_tracking_and_caps_oversized_values() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("wide.csv");
        let huge_val = "V".repeat(1024);
        std::fs::write(
            &file,
            format!(
                "id,mixed_id,payload\n1,11010119900101123X,{huge_val}\n2,10,{huge_val}\n3,20,{huge_val}\n4,30,{huge_val}\n5,40,{huge_val}\n6,50,{huge_val}\n"
            ),
        )
        .unwrap();

        // top_k == 0：不分配频率表，但仍保留 O(1) has_sensitive_pattern 标记
        let zero_rep = profile_file_with_progress(
            &file,
            &ProfileOptions {
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                top_k: 0,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert!(zero_rep.columns.iter().all(|c| c.top_values.is_empty()));
        assert!(zero_rep.columns[1].has_sensitive_pattern);
        assert!(!zero_rep.columns[0].has_sensitive_pattern);

        // top_k > 0：超过 256 B 的单元格不进频率表且标记 distinct_capped = true
        let capped_rep = profile_file_with_progress(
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
        assert!(capped_rep.columns[2].distinct_capped);
        assert!(capped_rep.columns[2].top_values.is_empty());
    }

    #[test]
    fn jagged_csv_maintains_exact_empty_count_and_rate_invariant() {
        let dir = tempdir().unwrap();

        // 精确复现 `a,b\n1,2\n3,4,5`：第 3 列应统计为 emptyCount=1, nonEmptyCount=1, emptyRate=50.0
        let f1 = dir.path().join("jagged_wider.csv");
        std::fs::write(&f1, "a,b\n1,2\n3,4,5\n").unwrap();
        let rep1 = profile_file_with_progress(
            &f1,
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
        assert_eq!(rep1.total_rows, 2);
        assert_eq!(rep1.column_count, 3);
        assert_eq!(rep1.columns[2].non_empty_count, 1);
        assert_eq!(rep1.columns[2].empty_count, 1);
        assert_eq!(rep1.columns[2].empty_rate, 50.0);
        for col in &rep1.columns {
            assert_eq!(col.empty_count + col.non_empty_count, rep1.total_rows);
        }

        // 混合更宽行、更短行、空单元格与空行
        let f2 = dir.path().join("jagged_mixed.csv");
        std::fs::write(&f2, "a,b\n1,2\n\n3\n4,,6,7\n8,9\n").unwrap();
        let rep2 = profile_file_with_progress(
            &f2,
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
        assert_eq!(rep2.total_rows, 4);
        assert_eq!(rep2.column_count, 4);
        assert_eq!(rep2.columns[1].empty_count, 2); // 行2缺列 + 行3空单元格
        assert_eq!(rep2.columns[1].non_empty_count, 2);
        assert_eq!(rep2.columns[2].empty_count, 3); // 行1/2/4 缺列
        assert_eq!(rep2.columns[2].non_empty_count, 1);
        assert_eq!(rep2.columns[2].empty_rate, 75.0);
        assert_eq!(rep2.columns[3].empty_count, 3);
        assert_eq!(rep2.columns[3].non_empty_count, 1);
        for col in &rep2.columns {
            assert_eq!(col.empty_count + col.non_empty_count, rep2.total_rows);
        }

        // 无表头参差 CSV
        let f3 = dir.path().join("jagged_no_header.csv");
        std::fs::write(&f3, "1,2\n3,4,5\n6\n").unwrap();
        let rep3 = profile_file_with_progress(
            &f3,
            &ProfileOptions {
                delimiter: ',',
                csv_quoted: true,
                has_header: false,
                top_k: 5,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(rep3.total_rows, 3);
        assert_eq!(rep3.column_count, 3);
        for col in &rep3.columns {
            assert_eq!(col.empty_count + col.non_empty_count, rep3.total_rows);
        }
        assert_eq!(rep3.columns[2].empty_count, 2);
        assert_eq!(rep3.columns[2].non_empty_count, 1);
    }

    #[test]
    fn ultra_wide_70001_column_csv_caps_columns_and_reports_omitted_columns() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("ultra_wide.csv");
        let cols = 70_001usize;
        let mut header = String::with_capacity(cols * 4);
        let mut row1 = String::with_capacity(cols * 2);
        let mut row2 = String::with_capacity(cols * 2);
        for i in 0..cols {
            if i > 0 {
                header.push(',');
                row1.push(',');
                row2.push(',');
            }
            header.push_str(&format!("c{i}"));
            row1.push('1');
            row2.push('2');
        }
        std::fs::write(&file, format!("{header}\n{row1}\n{row2}\n")).unwrap();

        let report = profile_file_with_progress(
            &file,
            &ProfileOptions {
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                top_k: 0,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_rows, 2);
        assert_eq!(report.column_count, cols);
        assert_eq!(report.columns.len(), MAX_PROFILE_COLUMNS);
        assert_eq!(report.omitted_columns, cols - MAX_PROFILE_COLUMNS);
        for col in &report.columns {
            assert_eq!(col.empty_count + col.non_empty_count, report.total_rows);
        }

        // 经过 ai_context 脱敏后应传播 omitted_columns 并标记 BudgetMeta.truncated = true
        let (san, meta, _) = crate::ai_context::sanitize_profile_report_with_header(
            &report,
            crate::tool_registry::DataAccessLevel::Metadata,
            Some(','),
            Some(&header),
            16_384,
        );
        assert!(meta.truncated);
        assert!(meta.omitted_items >= cols - MAX_PROFILE_COLUMNS);
        assert!(san.columns.len() <= MAX_PROFILE_COLUMNS);
    }

    #[test]
    fn overlong_headers_classify_before_truncation_and_disambiguate_shared_prefixes() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("long_headers.csv");

        // 边界：255 / 256 / 257 字节及共享 256 字节前缀的 2 个不同超长表头
        let h_255 = format!("{}_password", "a".repeat(246)); // 246 + 9 = 255
        let h_256 = format!("{}_password", "b".repeat(247)); // 247 + 9 = 256
        let shared_prefix = "c".repeat(256);
        let h_257_pwd = format!("{shared_prefix}_password"); // > 256，末尾 _password 会被截断
        let h_257_other = format!("{shared_prefix}_region"); // 与上一列共享前 256 字节

        assert_eq!(h_255.len(), 255);
        assert_eq!(h_256.len(), 256);
        assert!(h_257_pwd.len() > 256);
        assert!(h_257_other.len() > 256);

        let content = format!(
            "{h_255},{h_256},{h_257_pwd},{h_257_other}\n\
             Secret255_1,Secret256_1,Secret257_1,CN-EAST\n\
             Secret255_2,Secret256_2,Secret257_2,CN-WEST\n"
        );
        std::fs::write(&file, content).unwrap();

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

        assert_eq!(report.truncated_headers, 2);
        assert_eq!(report.columns[0].name.len(), 255);
        assert_eq!(report.columns[1].name.len(), 256);
        assert!(report.columns[2].name.len() <= MAX_PROFILE_HEADER_BYTES);
        assert!(report.columns[3].name.len() <= MAX_PROFILE_HEADER_BYTES);
        assert_ne!(
            report.columns[2].name, report.columns[3].name,
            "共享 256 字节前缀的不同超长表头必须通过哈希后缀区分"
        );
        assert!(report.columns[0].is_credential_header);
        assert!(report.columns[1].is_credential_header);
        assert!(report.columns[2].is_credential_header);
        assert!(!report.columns[3].is_credential_header);

        // 在 Masked 与 Raw 模式下，255 / 256 / 257 字节 _password 列均必须强制擦除 topValues
        for level in [
            crate::tool_registry::DataAccessLevel::Masked,
            crate::tool_registry::DataAccessLevel::Raw,
        ] {
            let (san, meta, _) = crate::ai_context::sanitize_profile_report(&report, level, 16_384);
            assert!(
                meta.truncated,
                "truncated_headers > 0 应传播 truncated=true"
            );
            assert_eq!(san.truncated_headers, 2);
            let json = serde_json::to_string(&san).unwrap();
            for secret in [
                "Secret255_1",
                "Secret255_2",
                "Secret256_1",
                "Secret256_2",
                "Secret257_1",
                "Secret257_2",
            ] {
                assert!(
                    !json.contains(secret),
                    "level={level:?} leaked {secret}: {json}"
                );
            }
            assert_ne!(san.columns[2].name, san.columns[3].name);
            assert!(json.contains("CN-EAST"));
        }
    }
}
