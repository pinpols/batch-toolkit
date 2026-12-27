use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64};

use serde::{Deserialize, Serialize};

use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{for_each_delimited_field, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{ProgressEmitter, TaskProgress};
use crate::rules::parse_decimal_scaled;

mod matcher;
mod partition;

use matcher::{MultisetMatcher, SideRow};
use partition::{export_diffs_csv, reconcile_partitioned_external};

type RowFingerprint = (u64, u64);

const DEFAULT_MAX_DIFFS: usize = 100;
/// 内存直算默认键上限与字节预算（6 MiB 索引预算，确保 500K~10M+ 行及高基数热点主键对账进程 RSS 稳定 < 32 MB）。
const DEFAULT_MAX_KEYS: usize = 2_000_000;
const DEFAULT_IN_MEMORY_BYTE_BUDGET: usize = 6 * 1024 * 1024;
const EXTERNAL_PARTITIONS: usize = 64;
const SUB_PARTITION_THRESHOLD_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SUB_PARTITION_DEPTH: u32 = 3;
static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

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
    #[serde(default)]
    pub duplicate_left_keys: u64,
    #[serde(default)]
    pub duplicate_right_keys: u64,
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
    if let Some(ref export_path) = options.export_diff_path {
        ensure_distinct_io_paths(&[left_path, right_path], &[Path::new(export_path)])?;
    }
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
    let max_keys = options.max_keys.unwrap_or(DEFAULT_MAX_KEYS).max(4);
    let tolerance_scaled = options
        .amount_tolerance
        .as_deref()
        .and_then(|s| parse_decimal_scaled(s.trim()))
        .map(i128::abs);
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    let est_keys = (left_file.metadata().map(|m| m.len() / 64).unwrap_or(0) as usize)
        .min(max_keys)
        .min(65_536);
    // 第一趟：流式扫描左侧文件，按实际字节预算（10 MiB）与键上限双控内存
    let mut matcher = MultisetMatcher::new(est_keys);
    let mut left_reader = BufReader::with_capacity(256 * 1024, left_file);
    let mut buf = Vec::with_capacity(4096);
    let mut bytes_processed: u64 = 0;
    let mut left_line: u64 = 0;
    let mut left_records: u64 = 0;
    let mut overflowed_to_disk = false;

    loop {
        let n = read_line_bounded(
            &mut left_reader,
            &mut buf,
            DEFAULT_MAX_LINE_BYTES,
            left_path,
            cancel,
        )?;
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
        if (left_records as usize) <= max_keys
            && matcher.estimated_bytes <= DEFAULT_IN_MEMORY_BYTE_BUDGET
        {
            matcher.insert_left(
                key,
                SideRow {
                    line_no: left_line,
                    fp: row_hash,
                    amt: amount_val,
                },
            );
        } else {
            // 超过内存字节预算或键阈值，立即释放内存索引并切换 64 路自适应外排哈希分桶对账
            overflowed_to_disk = true;
            break;
        }
        emitter.maybe_emit(bytes_processed, left_line);
    }

    if overflowed_to_disk {
        drop(matcher);
        drop(left_reader);
        drop(right_file);
        return reconcile_partitioned_external(
            left_path,
            right_path,
            options,
            tolerance_scaled,
            max_diffs,
            cancel,
            &mut emitter,
        );
    }

    let key_limit_reached = false;

    // 第二趟：流式扫描右侧文件，实时执行顺序无关 1 对 1 多重集合比对
    let mut right_reader = BufReader::with_capacity(256 * 1024, right_file);
    let mut right_line: u64 = 0;
    let mut right_records: u64 = 0;
    let mut diffs = Vec::new();

    loop {
        let n = read_line_bounded(
            &mut right_reader,
            &mut buf,
            DEFAULT_MAX_LINE_BYTES,
            right_path,
            cancel,
        )?;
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

        matcher.match_right(
            key,
            SideRow {
                line_no: right_line,
                fp: row_hash,
                amt: amount_val,
            },
            tolerance_scaled,
            max_diffs,
            &mut diffs,
        );
        // 双侧统一内存预算：若右侧去重集合或挂起记录导致超限（如左 2 行右 50 万行），立即释放并切换外排分桶
        if matcher.estimated_bytes > DEFAULT_IN_MEMORY_BYTE_BUDGET
            || (right_records as usize) > max_keys
        {
            drop(matcher);
            drop(right_reader);
            drop(left_reader);
            return reconcile_partitioned_external(
                left_path,
                right_path,
                options,
                tolerance_scaled,
                max_diffs,
                cancel,
                &mut emitter,
            );
        }
        emitter.maybe_emit(bytes_processed, left_line + right_line);
    }

    let (
        matched_count,
        left_only_count,
        right_only_count,
        mismatch_count,
        duplicate_left_keys,
        duplicate_right_keys,
    ) = matcher.finalize(tolerance_scaled, max_diffs, &mut diffs);

    let exported_path = export_diffs_csv(options.export_diff_path.as_deref(), &diffs)?;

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
        duplicate_left_keys,
        duplicate_right_keys,
        identical: left_only_count == 0
            && right_only_count == 0
            && mismatch_count == 0
            && left_records == right_records,
        key_limit_reached,
        elapsed_ms,
        exported_path,
        diffs,
    })
}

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
    let fast_whole_row_hash =
        options.ignore_columns.is_empty() && !(use_tolerance && options.amount_column.is_some());

    let mut acc = FingerprintAcc::new();
    let mut amount_val: Option<i128> = None;
    let mut single_key: Option<String> = None;
    let mut composite_parts: Vec<Option<String>> = if options.key_columns.is_empty() {
        Vec::new()
    } else {
        vec![None; options.key_columns.len()]
    };

    for_each_delimited_field(&text, delim, options.csv_quoted, |idx, cell| {
        let skip_for_hash = fast_whole_row_hash
            || options.ignore_columns.contains(&idx)
            || (use_tolerance && options.amount_column == Some(idx));
        if !skip_for_hash {
            acc.update(cell.as_bytes());
            acc.update(&[0x1F]);
        }
        if use_tolerance && options.amount_column == Some(idx) {
            amount_val = parse_decimal_scaled(cell.trim());
        }
        if !options.key_columns.is_empty() {
            for (slot, &key_idx) in options.key_columns.iter().enumerate() {
                if key_idx == idx {
                    composite_parts[slot] = Some(cell.to_string());
                }
            }
        } else if options.key_column == Some(idx) {
            single_key = Some(cell.to_string());
        }
    });

    let row_hash = if fast_whole_row_hash {
        fingerprint_bytes(content)
    } else {
        acc.finish()
    };

    let key = if !options.key_columns.is_empty() {
        composite_parts
            .into_iter()
            .map(|p| p.unwrap_or_default())
            .collect::<Vec<_>>()
            .join("|")
    } else if let Some(k) = single_key {
        k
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

    #[test]
    fn reconciles_beyond_max_keys_via_external_partitions() {
        let dir = tempdir().unwrap();
        let left = dir.path().join("left_big.csv");
        let right = dir.path().join("right_big.csv");

        let mut l_buf = String::from("id,amt\n");
        let mut r_buf = String::from("id,amt\n");
        for i in 1..=30 {
            l_buf.push_str(&format!("K{i:03},{}.00\n", i * 10));
            if i == 5 {
                // 仅左侧存在
                continue;
            }
            if i == 12 {
                // 值不一致
                r_buf.push_str(&format!("K{i:03},9999.00\n"));
            } else {
                r_buf.push_str(&format!("K{i:03},{}.00\n", i * 10));
            }
        }
        r_buf.push_str("K999,1.00\n"); // 仅右侧存在
        fs::write(&left, l_buf).unwrap();
        fs::write(&right, r_buf).unwrap();

        let opts = ReconcileOptions {
            max_keys: Some(5), // 强制触发 16 路外排哈希分桶
            ..ReconcileOptions::default()
        };
        let report = reconcile_files_with_progress(&left, &right, &opts, None, |_| {}).unwrap();
        assert!(!report.key_limit_reached);
        assert_eq!(report.left_records, 30);
        assert_eq!(report.right_records, 30);
        assert_eq!(report.matched_count, 28);
        assert_eq!(report.left_only_count, 1);
        assert_eq!(report.right_only_count, 1);
        assert_eq!(report.mismatch_count, 1);
    }

    #[test]
    fn duplicate_keys_never_produce_false_identical_in_memory_or_external() {
        let dir = tempdir().unwrap();
        let left = dir.path().join("dup_left.csv");
        let right = dir.path().join("dup_right.csv");
        fs::write(&left, "1,A\n1,B\n").unwrap();
        fs::write(&right, "1,B\n1,B\n").unwrap();

        for max_keys in [1000, 1] {
            let opts = ReconcileOptions {
                skip_header: false,
                max_keys: Some(max_keys),
                ..ReconcileOptions::default()
            };
            let rep = reconcile_files_with_progress(&left, &right, &opts, None, |_| {}).unwrap();
            assert!(!rep.identical, "max_keys={max_keys} 不得误判为一致");
            assert_eq!(rep.matched_count, 1);
            assert_eq!(rep.mismatch_count, 1);
            assert_eq!(rep.left_only_count, 0);
            assert_eq!(rep.right_only_count, 0);
            assert_eq!(rep.duplicate_left_keys, 1);
            assert_eq!(rep.duplicate_right_keys, 1);
            // 记录数守恒断言
            assert_eq!(
                rep.matched_count + rep.mismatch_count + rep.left_only_count,
                rep.left_records
            );
            assert_eq!(
                rep.matched_count + rep.mismatch_count + rep.right_only_count,
                rep.right_records
            );
        }

        // 左侧 2 条、右侧 1 条
        fs::write(&right, "1,B\n").unwrap();
        let rep = reconcile_files_with_progress(
            &left,
            &right,
            &ReconcileOptions {
                skip_header: false,
                ..ReconcileOptions::default()
            },
            None,
            |_| {},
        )
        .unwrap();
        assert!(!rep.identical);
        assert_eq!(rep.matched_count, 1);
        assert_eq!(rep.left_only_count, 1);
        assert_eq!(rep.mismatch_count, 0);
    }

    #[test]
    fn reconciles_duplicate_full_rows_and_empty_values_consistently() {
        let dir = tempdir().unwrap();
        let left = dir.path().join("dup_l.csv");
        let right = dir.path().join("dup_r.csv");
        fs::write(&left, ",\n,\n1,A\n").unwrap();
        fs::write(&right, ",\n1,A\n1,A\n").unwrap();

        let rep = reconcile_files_with_progress(
            &left,
            &right,
            &ReconcileOptions {
                key_column: None,
                skip_header: false,
                ..ReconcileOptions::default()
            },
            None,
            |_| {},
        )
        .unwrap();

        assert!(!rep.identical);
        assert_eq!(rep.matched_count, 2);
        assert_eq!(rep.left_only_count, 1);
        assert_eq!(rep.right_only_count, 1);
        assert_eq!(
            rep.matched_count + rep.mismatch_count + rep.left_only_count,
            rep.left_records
        );
        assert_eq!(
            rep.matched_count + rep.mismatch_count + rep.right_only_count,
            rep.right_records
        );
    }

    #[test]
    fn tolerance_matching_is_permutation_invariant_for_duplicate_keys() {
        let dir = tempdir().unwrap();
        let left = dir.path().join("tol_l.csv");
        let right_a = dir.path().join("tol_ra.csv");
        let right_b = dir.path().join("tol_rb.csv");

        fs::write(&left, "1,10\n1,12\n").unwrap();
        fs::write(&right_a, "1,11\n1,10\n").unwrap();
        fs::write(&right_b, "1,10\n1,11\n").unwrap();

        let opts = ReconcileOptions {
            delimiter: Some(','),
            csv_quoted: true,
            key_column: Some(0),
            amount_column: Some(1),
            amount_tolerance: Some("1".to_string()),
            skip_header: false,
            ..ReconcileOptions::default()
        };

        let rep_a = reconcile_files_with_progress(&left, &right_a, &opts, None, |_| {}).unwrap();
        let rep_b = reconcile_files_with_progress(&left, &right_b, &opts, None, |_| {}).unwrap();

        assert!(rep_a.identical);
        assert!(rep_b.identical);
        assert_eq!(rep_a.matched_count, 2);
        assert_eq!(rep_b.matched_count, 2);
        assert_eq!(rep_a.mismatch_count, 0);
        assert_eq!(rep_b.mismatch_count, 0);
    }

    #[test]
    fn duplicate_rows_emit_distinct_real_physical_line_numbers() {
        let dir = tempdir().unwrap();
        let left = dir.path().join("dup_l.csv");
        let right = dir.path().join("dup_r.csv");
        // 表头在第 1 行；三条重复记录分别位于物理行 2、3、4
        fs::write(&left, "id,val\n1,A\n1,A\n1,A\n").unwrap();
        fs::write(&right, "id,val\n1,A\n").unwrap();

        let rep = reconcile_files_with_progress(
            &left,
            &right,
            &ReconcileOptions {
                max_diffs: Some(10),
                ..ReconcileOptions::default()
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(rep.matched_count, 1);
        assert_eq!(rep.left_only_count, 2);
        assert_eq!(rep.diffs.len(), 2);
        let lines: Vec<u64> = rep.diffs.iter().filter_map(|d| d.left_line).collect();
        // 行 2 被右侧消费，剩余未匹配差异必须指向不同的真实物理行 3 和 4
        assert_eq!(lines, vec![3, 4]);
    }

    #[test]
    fn duplicate_rows_beyond_sample_cap_aggregate_instead_of_repeating_line() {
        let dir = tempdir().unwrap();
        let left = dir.path().join("dup70_l.csv");
        let right = dir.path().join("dup68_r.csv");
        let mut l_str = String::from("id,val\n");
        let mut r_str = String::from("id,val\n");
        for _ in 0..70 {
            l_str.push_str("1,A\n");
        }
        for _ in 0..68 {
            r_str.push_str("1,A\n");
        }
        fs::write(&left, l_str).unwrap();
        fs::write(&right, r_str).unwrap();

        let rep = reconcile_files_with_progress(
            &left,
            &right,
            &ReconcileOptions {
                max_diffs: Some(10),
                ..ReconcileOptions::default()
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(rep.matched_count, 68);
        assert_eq!(rep.left_only_count, 2);
        // 超过 64 行采样上限后必须输出 1 条聚合差异，禁止重复输出两条相同的 leftLine=71
        assert_eq!(rep.diffs.len(), 1);
        assert_eq!(rep.diffs[0].left_line, Some(71));
        assert!(
            rep.diffs[0].detail.contains("聚合 2 条"),
            "detail should indicate aggregation: {}",
            rep.diffs[0].detail
        );
    }

    #[test]
    fn high_cardinality_hot_key_uses_value_partition_with_exact_counts() {
        let dir = tempdir().unwrap();
        let left = dir.path().join("hot_l.csv");
        let right = dir.path().join("hot_r.csv");

        // 构造单热点主键下 6000 条不同值记录（3000 相同 + 2000 值差异 + 1000 左多），强制走外排分桶
        let mut l_content = String::from("id,val\n");
        let mut r_content = String::from("id,val\n");
        for i in 0..3000 {
            l_content.push_str(&format!("HOT,SAME_{i:06}\n"));
            r_content.push_str(&format!("HOT,SAME_{i:06}\n"));
        }
        for i in 0..2000 {
            l_content.push_str(&format!("HOT,L_ONLY_{i:06}\n"));
            r_content.push_str(&format!("HOT,R_ONLY_{i:06}\n"));
        }
        for i in 0..1000 {
            l_content.push_str(&format!("HOT,EXTRA_L_{i:06}\n"));
        }
        fs::write(&left, &l_content).unwrap();
        fs::write(&right, &r_content).unwrap();

        let rep = reconcile_files_with_progress(
            &left,
            &right,
            &ReconcileOptions {
                max_keys: Some(64),
                max_diffs: Some(20),
                ..ReconcileOptions::default()
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(rep.matched_count, 3000);
        assert_eq!(rep.mismatch_count, 2000);
        assert_eq!(rep.left_only_count, 1000);
        assert_eq!(rep.right_only_count, 0);
        assert_eq!(rep.duplicate_left_keys, 5999);
        assert_eq!(rep.duplicate_right_keys, 4999);
        assert_eq!(rep.diffs.len(), 20);
    }
}
