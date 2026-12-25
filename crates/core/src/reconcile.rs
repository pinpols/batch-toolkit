use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::inspect::{split_delimited_fields, InspectError};
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::rules::parse_decimal_scaled;

const DEFAULT_MAX_DIFFS: usize = 100;
/// 防止极端大基数文件吃光内存的键数量上限保护（默认 2,000,000 键）。
const DEFAULT_MAX_KEYS: usize = 2_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileOptions {
    pub delimiter: Option<char>,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    /// 可选主键列（0-based）；为空时按整行内容哈希比对。
    pub key_column: Option<usize>,
    /// 可选复合主键列（0-based，如 `[0, 1]`）；非空时优先于 `key_column`。
    #[serde(default)]
    pub key_columns: Vec<usize>,
    /// 可选忽略对比列（如时间戳、流水备注等不参与差异判定）。
    #[serde(default)]
    pub ignore_columns: Vec<usize>,
    /// 可选金额容差列（0-based）与允许的最大绝对差值（十进制字符串，如 `"0.01"`）。
    #[serde(default)]
    pub amount_column: Option<usize>,
    #[serde(default)]
    pub amount_tolerance: Option<String>,
    #[serde(default)]
    pub skip_header: bool,
    pub max_diffs: Option<usize>,
    pub max_keys: Option<usize>,
    pub export_diff_path: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for ReconcileOptions {
    fn default() -> Self {
        Self {
            delimiter: Some(','),
            csv_quoted: true,
            key_column: Some(0),
            key_columns: Vec::new(),
            ignore_columns: Vec::new(),
            amount_column: None,
            amount_tolerance: None,
            skip_header: true,
            max_diffs: Some(DEFAULT_MAX_DIFFS),
            max_keys: Some(DEFAULT_MAX_KEYS),
            export_diff_path: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiffKind {
    LeftOnly,
    RightOnly,
    ValueMismatch,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileDiffItem {
    pub kind: DiffKind,
    pub key: String,
    pub left_line: Option<u64>,
    pub right_line: Option<u64>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileReport {
    pub left_file: String,
    pub right_file: String,
    pub left_records: u64,
    pub right_records: u64,
    pub matched_count: u64,
    pub left_only_count: u64,
    pub right_only_count: u64,
    pub mismatch_count: u64,
    pub identical: bool,
    pub key_limit_reached: bool,
    pub elapsed_ms: u64,
    pub exported_path: Option<String>,
    pub diffs: Vec<ReconcileDiffItem>,
}

/// 双文件流式离线对账：按主键列（或整行哈希）比对左右文件，输出左多 / 右多 / 字段不一致统计与样本。
pub fn reconcile_files_with_progress<F>(
    left_path: &Path,
    right_path: &Path,
    options: &ReconcileOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<ReconcileReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let left_file = File::open(left_path).map_err(|source| InspectError::Io {
        path: left_path.display().to_string(),
        source,
    })?;
    let right_file = File::open(right_path).map_err(|source| InspectError::Io {
        path: right_path.display().to_string(),
        source,
    })?;
    let total_bytes = left_file
        .metadata()
        .map_err(|source| InspectError::Io {
            path: left_path.display().to_string(),
            source,
        })?
        .len()
        + right_file
            .metadata()
            .map_err(|source| InspectError::Io {
                path: right_path.display().to_string(),
                source,
            })?
            .len();

    let max_diffs = options
        .max_diffs
        .unwrap_or(DEFAULT_MAX_DIFFS)
        .clamp(1, 5000);
    let max_keys = options.max_keys.unwrap_or(DEFAULT_MAX_KEYS).max(100);
    let tolerance_scaled = options
        .amount_tolerance
        .as_deref()
        .and_then(|s| parse_decimal_scaled(s.trim()))
        .map(i128::abs);
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    // 第一趟：流式扫描左侧文件，用紧凑 16 字节非加密双路指纹索引每条记录（降 CPU 5~10x 并节省内存）
    let mut left_index: HashMap<String, (u64, RowFingerprint, Option<i128>, bool)> = HashMap::new();
    let mut left_reader = BufReader::with_capacity(256 * 1024, left_file);
    let mut buf = Vec::with_capacity(4096);
    let mut bytes_processed: u64 = 0;
    let mut left_line: u64 = 0;
    let mut left_records: u64 = 0;
    let mut key_limit_reached = false;

    loop {
        if left_line.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        buf.clear();
        let n = left_reader
            .read_until(b'\n', &mut buf)
            .map_err(|source| InspectError::Io {
                path: left_path.display().to_string(),
                source,
            })?;
        if n == 0 {
            break;
        }
        bytes_processed += n as u64;
        left_line += 1;
        if options.skip_header && left_line == 1 {
            continue;
        }
        let content = strip_bom_if_first(left_line, trim_crlf(&buf));
        if content.is_empty() {
            continue;
        }
        left_records += 1;
        let (key, row_hash, amount_val) =
            extract_row_signature(content, options, tolerance_scaled.is_some());
        if left_index.len() < max_keys {
            left_index.insert(key, (left_line, row_hash, amount_val, false));
        } else {
            key_limit_reached = true;
        }
        emitter.maybe_emit(bytes_processed, left_line);
    }

    // 第二趟：流式扫描右侧文件，实时比对并记录差异
    let mut right_reader = BufReader::with_capacity(256 * 1024, right_file);
    let mut right_line: u64 = 0;
    let mut right_records: u64 = 0;
    let mut matched_count: u64 = 0;
    let mut right_only_count: u64 = 0;
    let mut mismatch_count: u64 = 0;
    let mut diffs = Vec::new();

    loop {
        if right_line.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        buf.clear();
        let n = right_reader
            .read_until(b'\n', &mut buf)
            .map_err(|source| InspectError::Io {
                path: right_path.display().to_string(),
                source,
            })?;
        if n == 0 {
            break;
        }
        bytes_processed += n as u64;
        right_line += 1;
        if options.skip_header && right_line == 1 {
            continue;
        }
        let content = strip_bom_if_first(right_line, trim_crlf(&buf));
        if content.is_empty() {
            continue;
        }
        right_records += 1;
        let (key, row_hash, amount_val) =
            extract_row_signature(content, options, tolerance_scaled.is_some());

        match left_index.get_mut(&key) {
            Some((l_line, l_hash, l_amt, seen)) => {
                *seen = true;
                let within_tolerance = match (tolerance_scaled, *l_amt, amount_val) {
                    (Some(tol), Some(la), Some(ra)) => (la - ra).abs() <= tol,
                    (None, _, _) => true,
                    _ => false,
                };
                if *l_hash == row_hash && within_tolerance {
                    matched_count += 1;
                } else {
                    mismatch_count += 1;
                    if diffs.len() < max_diffs {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::ValueMismatch,
                            key,
                            left_line: Some(*l_line),
                            right_line: Some(right_line),
                            detail: if *l_hash == row_hash {
                                "金额差异超出允许容差".to_string()
                            } else {
                                "同主键但字段内容不一致".to_string()
                            },
                        });
                    }
                }
            }
            None => {
                right_only_count += 1;
                if diffs.len() < max_diffs {
                    diffs.push(ReconcileDiffItem {
                        kind: DiffKind::RightOnly,
                        key,
                        left_line: None,
                        right_line: Some(right_line),
                        detail: "仅存在于右侧文件".to_string(),
                    });
                }
            }
        }
        emitter.maybe_emit(bytes_processed, left_line + right_line);
    }

    // 统计左侧独有记录
    let mut left_only_count: u64 = 0;
    for (key, (l_line, _, _, seen)) in left_index {
        if !seen {
            left_only_count += 1;
            if diffs.len() < max_diffs {
                diffs.push(ReconcileDiffItem {
                    kind: DiffKind::LeftOnly,
                    key,
                    left_line: Some(l_line),
                    right_line: None,
                    detail: "仅存在于左侧文件".to_string(),
                });
            }
        }
    }

    let exported_path = if let Some(out) = options
        .export_diff_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let mut writer = BufWriter::with_capacity(
            256 * 1024,
            File::create(out).map_err(|source| InspectError::Io {
                path: out.to_string(),
                source,
            })?,
        );
        writeln!(writer, "kind,key,leftLine,rightLine,detail").map_err(|source| {
            InspectError::Io {
                path: out.to_string(),
                source,
            }
        })?;
        for item in &diffs {
            writeln!(
                writer,
                "{:?},{},{},{},{}",
                item.kind,
                item.key,
                item.left_line.map_or_else(String::new, |v| v.to_string()),
                item.right_line.map_or_else(String::new, |v| v.to_string()),
                item.detail
            )
            .map_err(|source| InspectError::Io {
                path: out.to_string(),
                source,
            })?;
        }
        writer.flush().map_err(|source| InspectError::Io {
            path: out.to_string(),
            source,
        })?;
        Some(out.to_string())
    } else {
        None
    };

    emitter.finish(bytes_processed, left_line + right_line);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_processed);

    Ok(ReconcileReport {
        left_file: left_path.display().to_string(),
        right_file: right_path.display().to_string(),
        left_records,
        right_records,
        matched_count,
        left_only_count,
        right_only_count,
        mismatch_count,
        identical: left_only_count == 0 && right_only_count == 0 && mismatch_count == 0,
        key_limit_reached,
        elapsed_ms,
        exported_path,
        diffs,
    })
}

/// 128 位紧凑非加密行指纹（双路 64-bit FNV-1a + SplitMix64 终混），用于离线对账行级比对：
/// 比每行计算 SHA-256 快 5~10 倍，且每条索引记录节省 16 字节内存。
type RowFingerprint = (u64, u64);

fn extract_row_signature(
    content: &[u8],
    options: &ReconcileOptions,
    use_tolerance: bool,
) -> (String, RowFingerprint, Option<i128>) {
    let needs_fields = options.delimiter.is_some()
        && (!options.key_columns.is_empty()
            || options.key_column.is_some()
            || !options.ignore_columns.is_empty()
            || (use_tolerance && options.amount_column.is_some()));

    if !needs_fields {
        let row_hash = fingerprint_bytes(content);
        let key = format!("{:016x}", row_hash.0);
        return (key, row_hash, None);
    }

    let delim = options.delimiter.unwrap_or(',');
    let text = String::from_utf8_lossy(content);
    let fields = split_delimited_fields(&text, delim, options.csv_quoted);

    // 计算参与内容比对的规范指纹（跳过忽略列与启用容差时的金额列）
    let row_hash = if options.ignore_columns.is_empty()
        && !(use_tolerance && options.amount_column.is_some())
    {
        fingerprint_bytes(content)
    } else {
        let mut acc = FingerprintAcc::new();
        for (idx, cell) in fields.iter().enumerate() {
            if options.ignore_columns.contains(&idx) {
                continue;
            }
            if use_tolerance && options.amount_column == Some(idx) {
                continue;
            }
            acc.update(cell.as_bytes());
            acc.update(&[0x1F]);
        }
        acc.finish()
    };

    let amount_val = if use_tolerance {
        options
            .amount_column
            .and_then(|idx| fields.get(idx))
            .and_then(|s| parse_decimal_scaled(s.trim()))
    } else {
        None
    };

    let key = if !options.key_columns.is_empty() {
        options
            .key_columns
            .iter()
            .map(|&idx| fields.get(idx).map_or("", String::as_str))
            .collect::<Vec<_>>()
            .join("|")
    } else if let Some(col_idx) = options.key_column {
        fields
            .get(col_idx)
            .cloned()
            .unwrap_or_else(|| format!("{:016x}", row_hash.0))
    } else {
        format!("{:016x}", row_hash.0)
    };

    (key, row_hash, amount_val)
}

struct FingerprintAcc {
    h1: u64,
    h2: u64,
    len: u64,
}

impl FingerprintAcc {
    fn new() -> Self {
        Self {
            h1: 0xcbf2_9ce4_8422_2325,
            h2: 0x8422_2325_cbf2_9ce4,
            len: 0,
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.h1 ^= u64::from(b);
            self.h1 = self.h1.wrapping_mul(0x0000_0100_0000_01b3);
            self.h2 = self.h2.rotate_left(7) ^ u64::from(b).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            self.h2 = self.h2.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        }
        self.len = self.len.wrapping_add(bytes.len() as u64);
    }

    fn finish(self) -> RowFingerprint {
        let mut a = self.h1 ^ self.len;
        a = (a ^ (a >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        a = (a ^ (a >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        a ^= a >> 31;

        let mut b = self.h2 ^ self.len.rotate_left(32);
        b = (b ^ (b >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        b = (b ^ (b >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        b ^= b >> 31;

        (a, b)
    }
}

fn fingerprint_bytes(bytes: &[u8]) -> RowFingerprint {
    let mut acc = FingerprintAcc::new();
    acc.update(bytes);
    acc.finish()
}

fn strip_bom_if_first(line: u64, bytes: &[u8]) -> &[u8] {
    if line == 1 && bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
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
    fn reconciles_two_csv_files_by_key_column() {
        let dir = tempdir().unwrap();
        let left = dir.path().join("left.csv");
        let right = dir.path().join("right.csv");
        fs::write(&left, "id,amt\n1,100\n2,200\n3,300\n").unwrap();
        fs::write(&right, "id,amt\n1,100\n2,250\n4,400\n").unwrap();

        let report = reconcile_files_with_progress(
            &left,
            &right,
            &ReconcileOptions::default(),
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.matched_count, 1);
        assert_eq!(report.mismatch_count, 1);
        assert_eq!(report.left_only_count, 1);
        assert_eq!(report.right_only_count, 1);
        assert!(!report.identical);
    }
}
