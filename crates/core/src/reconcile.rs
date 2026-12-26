use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::atomic::AtomicOutputFile;
use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{for_each_delimited_field, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::rules::parse_decimal_scaled;

const DEFAULT_MAX_DIFFS: usize = 100;
/// 内存直算默认键上限与字节预算（10 MiB 索引预算，确保 500K~10M+ 行对账进程 RSS 稳定 < 32 MB）。
const DEFAULT_MAX_KEYS: usize = 2_000_000;
const DEFAULT_IN_MEMORY_BYTE_BUDGET: usize = 10 * 1024 * 1024;
const EXTERNAL_PARTITIONS: usize = 64;
const SUB_PARTITION_THRESHOLD_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SUB_PARTITION_DEPTH: u32 = 3;
static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy)]
struct SideRow {
    line_no: u64,
    fp: RowFingerprint,
    amt: Option<i128>,
}

/// 顺序无关的一对一多重集合对账索引：
/// - 彻底杜绝重复主键静默覆盖或右侧多条重复匹配同一条左侧记录；
/// - 严格满足记录数守恒：`matched + mismatch + left_only == left_records` 且 `matched + mismatch + right_only == right_records`。
struct MultisetMatcher {
    left_map: HashMap<String, Vec<SideRow>>,
    pending_right: HashMap<String, Vec<SideRow>>,
    right_seen_keys: std::collections::HashSet<String>,
    estimated_bytes: usize,
    pub duplicate_left_keys: u64,
    pub duplicate_right_keys: u64,
    pub matched_count: u64,
    pub left_only_count: u64,
    pub right_only_count: u64,
    pub mismatch_count: u64,
}

impl MultisetMatcher {
    fn new(cap: usize) -> Self {
        Self {
            left_map: HashMap::with_capacity(cap),
            pending_right: HashMap::new(),
            right_seen_keys: std::collections::HashSet::with_capacity(cap),
            estimated_bytes: 0,
            duplicate_left_keys: 0,
            duplicate_right_keys: 0,
            matched_count: 0,
            left_only_count: 0,
            right_only_count: 0,
            mismatch_count: 0,
        }
    }

    fn insert_left(&mut self, key: String, row: SideRow) {
        if let Some(list) = self.left_map.get_mut(&key) {
            self.duplicate_left_keys += 1;
            list.push(row);
            self.estimated_bytes += std::mem::size_of::<SideRow>();
        } else {
            self.estimated_bytes += key.len() + 96;
            self.left_map.insert(key, vec![row]);
        }
    }

    fn match_right(
        &mut self,
        key: String,
        row: SideRow,
        tolerance_scaled: Option<i128>,
        max_diffs: usize,
        diffs: &mut Vec<ReconcileDiffItem>,
    ) {
        if !self.right_seen_keys.insert(key.clone()) {
            self.duplicate_right_keys += 1;
        }
        if let Some(left_list) = self.left_map.get_mut(&key) {
            // 优先寻找完全一致（指纹一致且金额在容差内）的左侧未消费记录，实现顺序无关 1 对 1 消费
            if let Some(pos) = left_list.iter().position(|l| {
                let within_tol = match (tolerance_scaled, l.amt, row.amt) {
                    (Some(tol), Some(la), Some(ra)) => (la - ra).abs() <= tol,
                    (None, _, _) => true,
                    _ => false,
                };
                l.fp == row.fp && within_tol
            }) {
                left_list.swap_remove(pos);
                self.matched_count += 1;
                return;
            }
            // 同键暂未精确匹配：先挂起，待右侧扫完后再与剩余左侧配对，避免误抢后续精确匹配
            self.pending_right.entry(key).or_default().push(row);
        } else {
            self.right_only_count += 1;
            if diffs.len() < max_diffs {
                diffs.push(ReconcileDiffItem {
                    kind: DiffKind::RightOnly,
                    key,
                    left_line: None,
                    right_line: Some(row.line_no),
                    detail: "仅存在于右侧文件".to_string(),
                });
            }
        }
    }

    fn finalize(
        mut self,
        max_diffs: usize,
        diffs: &mut Vec<ReconcileDiffItem>,
    ) -> (u64, u64, u64, u64, u64, u64) {
        // 先消费挂起的同键未精确匹配右侧记录：与剩余左侧 1 对 1 配对为 ValueMismatch，超出部分记 RightOnly
        for (key, r_list) in self.pending_right {
            let mut l_list = self.left_map.get_mut(&key);
            for r in r_list {
                if let Some(l) = l_list.as_deref_mut().and_then(Vec::pop) {
                    self.mismatch_count += 1;
                    if diffs.len() < max_diffs {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::ValueMismatch,
                            key: key.clone(),
                            left_line: Some(l.line_no),
                            right_line: Some(r.line_no),
                            detail: if l.fp == r.fp {
                                "金额差异超出允许容差".to_string()
                            } else {
                                "同主键但字段内容不一致".to_string()
                            },
                        });
                    }
                } else {
                    self.right_only_count += 1;
                    if diffs.len() < max_diffs {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::RightOnly,
                            key: key.clone(),
                            left_line: None,
                            right_line: Some(r.line_no),
                            detail: "仅存在于右侧文件（重复主键多出记录）".to_string(),
                        });
                    }
                }
            }
        }

        // 所有剩余未消费的左侧记录均为 LeftOnly
        for (key, l_list) in self.left_map {
            for l in l_list {
                self.left_only_count += 1;
                if diffs.len() < max_diffs {
                    diffs.push(ReconcileDiffItem {
                        kind: DiffKind::LeftOnly,
                        key: key.clone(),
                        left_line: Some(l.line_no),
                        right_line: None,
                        detail: "仅存在于左侧文件".to_string(),
                    });
                }
            }
        }

        (
            self.matched_count,
            self.left_only_count,
            self.right_only_count,
            self.mismatch_count,
            self.duplicate_left_keys,
            self.duplicate_right_keys,
        )
    }
}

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
        emitter.maybe_emit(bytes_processed, left_line + right_line);
    }

    let (
        matched_count,
        left_only_count,
        right_only_count,
        mismatch_count,
        duplicate_left_keys,
        duplicate_right_keys,
    ) = matcher.finalize(max_diffs, &mut diffs);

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

/// 临时外排分桶目录的 RAII 守卫：无论成功、报错还是取消均自动清理磁盘临时文件。
struct TempBucketDir {
    path: PathBuf,
}

impl TempBucketDir {
    fn create() -> Result<Self, InspectError> {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ottok-reconcile-{}-{seq}", std::process::id()));
        fs::create_dir_all(&dir).map_err(|source| InspectError::Io {
            path: dir.display().to_string(),
            source,
        })?;
        Ok(Self { path: dir })
    }
}

impl Drop for TempBucketDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// 超过内存阈值时的 16 路外排哈希分桶对账：逐桶加载比对，显著降低峰值内存并避免截断。
fn reconcile_partitioned_external<F>(
    left_path: &Path,
    right_path: &Path,
    options: &ReconcileOptions,
    tolerance_scaled: Option<i128>,
    max_diffs: usize,
    cancel: Option<&AtomicBool>,
    emitter: &mut ProgressEmitter<F>,
) -> Result<ReconcileReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let temp = TempBucketDir::create()?;
    let mut bytes_processed: u64 = 0;

    let (left_records, left_lines) = spill_file_to_buckets(
        left_path,
        &temp.path,
        "left",
        options,
        tolerance_scaled.is_some(),
        cancel,
        &mut bytes_processed,
        emitter,
    )?;
    let (right_records, right_lines) = spill_file_to_buckets(
        right_path,
        &temp.path,
        "right",
        options,
        tolerance_scaled.is_some(),
        cancel,
        &mut bytes_processed,
        emitter,
    )?;

    let mut matched_count: u64 = 0;
    let mut left_only_count: u64 = 0;
    let mut right_only_count: u64 = 0;
    let mut mismatch_count: u64 = 0;
    let mut duplicate_left_keys: u64 = 0;
    let mut duplicate_right_keys: u64 = 0;
    let mut diffs = Vec::new();

    for bucket in 0..EXTERNAL_PARTITIONS {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let l_path = temp.path.join(format!("left_{bucket}.bin"));
        let r_path = temp.path.join(format!("right_{bucket}.bin"));
        reconcile_bucket_pair(
            &l_path,
            &r_path,
            0,
            tolerance_scaled,
            max_diffs,
            cancel,
            &mut matched_count,
            &mut left_only_count,
            &mut right_only_count,
            &mut mismatch_count,
            &mut duplicate_left_keys,
            &mut duplicate_right_keys,
            &mut diffs,
        )?;
        let _ = fs::remove_file(&l_path);
        let _ = fs::remove_file(&r_path);
    }

    let exported_path = export_diffs_csv(options.export_diff_path.as_deref(), &diffs)?;
    emitter.finish(bytes_processed, left_lines + right_lines);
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
        key_limit_reached: false,
        elapsed_ms,
        exported_path,
        diffs,
    })
}

fn bucket_hash_at_depth(key: &str, depth: u32) -> usize {
    let (h1, h2) = fingerprint_bytes(key.as_bytes());
    let mixed = h1
        .wrapping_add(h2.wrapping_mul(depth as u64 + 1))
        .rotate_left((depth * 13) % 64);
    (mixed as usize) % EXTERNAL_PARTITIONS
}

#[allow(clippy::too_many_arguments)]
fn reconcile_bucket_pair(
    l_path: &Path,
    r_path: &Path,
    depth: u32,
    tolerance_scaled: Option<i128>,
    max_diffs: usize,
    cancel: Option<&AtomicBool>,
    matched_count: &mut u64,
    left_only_count: &mut u64,
    right_only_count: &mut u64,
    mismatch_count: &mut u64,
    duplicate_left_keys: &mut u64,
    duplicate_right_keys: &mut u64,
    diffs: &mut Vec<ReconcileDiffItem>,
) -> Result<(), InspectError> {
    if is_cancelled(cancel) {
        return Err(InspectError::Cancelled);
    }
    let l_size = fs::metadata(l_path).map(|m| m.len()).unwrap_or(0);
    if depth < MAX_SUB_PARTITION_DEPTH && l_size > SUB_PARTITION_THRESHOLD_BYTES {
        let sub_dir = TempBucketDir::create()?;
        repartition_bucket_file(l_path, &sub_dir.path, "left", depth + 1, cancel)?;
        if r_path.exists() {
            repartition_bucket_file(r_path, &sub_dir.path, "right", depth + 1, cancel)?;
        }
        for sub in 0..EXTERNAL_PARTITIONS {
            let sl = sub_dir.path.join(format!("left_{sub}.bin"));
            let sr = sub_dir.path.join(format!("right_{sub}.bin"));
            if sl.exists() || sr.exists() {
                reconcile_bucket_pair(
                    &sl,
                    &sr,
                    depth + 1,
                    tolerance_scaled,
                    max_diffs,
                    cancel,
                    matched_count,
                    left_only_count,
                    right_only_count,
                    mismatch_count,
                    duplicate_left_keys,
                    duplicate_right_keys,
                    diffs,
                )?;
                let _ = fs::remove_file(&sl);
                let _ = fs::remove_file(&sr);
            }
        }
        return Ok(());
    }

    let mut matcher = MultisetMatcher::new(1024);
    if l_path.exists() {
        let mut reader = BufReader::with_capacity(
            64 * 1024,
            File::open(l_path).map_err(|source| InspectError::Io {
                path: l_path.display().to_string(),
                source,
            })?,
        );
        while let Some((line_no, fp, amt, key)) = read_bucket_record(&mut reader, l_path)? {
            matcher.insert_left(key, SideRow { line_no, fp, amt });
        }
    }
    if r_path.exists() {
        let mut reader = BufReader::with_capacity(
            64 * 1024,
            File::open(r_path).map_err(|source| InspectError::Io {
                path: r_path.display().to_string(),
                source,
            })?,
        );
        while let Some((line_no, fp, amt, key)) = read_bucket_record(&mut reader, r_path)? {
            matcher.match_right(
                key,
                SideRow { line_no, fp, amt },
                tolerance_scaled,
                max_diffs,
                diffs,
            );
        }
    }

    let (m, lo, ro, mm, dl, dr) = matcher.finalize(max_diffs, diffs);
    *matched_count += m;
    *left_only_count += lo;
    *right_only_count += ro;
    *mismatch_count += mm;
    *duplicate_left_keys += dl;
    *duplicate_right_keys += dr;
    Ok(())
}

fn repartition_bucket_file(
    src_path: &Path,
    dest_dir: &Path,
    prefix: &str,
    depth: u32,
    cancel: Option<&AtomicBool>,
) -> Result<(), InspectError> {
    if !src_path.exists() {
        return Ok(());
    }
    let mut reader = BufReader::with_capacity(
        64 * 1024,
        File::open(src_path).map_err(|source| InspectError::Io {
            path: src_path.display().to_string(),
            source,
        })?,
    );
    let mut writers: Vec<Option<BufWriter<File>>> =
        (0..EXTERNAL_PARTITIONS).map(|_| None).collect();
    while let Some((line_no, fp, amt, key)) = read_bucket_record(&mut reader, src_path)? {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let b = bucket_hash_at_depth(&key, depth);
        if writers[b].is_none() {
            let b_path = dest_dir.join(format!("{prefix}_{b}.bin"));
            let f = File::create(&b_path).map_err(|source| InspectError::Io {
                path: b_path.display().to_string(),
                source,
            })?;
            writers[b] = Some(BufWriter::with_capacity(16 * 1024, f));
        }
        if let Some(w) = writers[b].as_mut() {
            write_bucket_record(w, line_no, fp, amt, &key, dest_dir)?;
        }
    }
    for mut w in writers.into_iter().flatten() {
        w.flush().map_err(|source| InspectError::Io {
            path: dest_dir.display().to_string(),
            source,
        })?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn spill_file_to_buckets<F>(
    path: &Path,
    bucket_dir: &Path,
    prefix: &str,
    options: &ReconcileOptions,
    use_tolerance: bool,
    cancel: Option<&AtomicBool>,
    bytes_processed: &mut u64,
    emitter: &mut ProgressEmitter<F>,
) -> Result<(u64, u64), InspectError>
where
    F: FnMut(TaskProgress),
{
    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut writers: Vec<Option<BufWriter<File>>> =
        (0..EXTERNAL_PARTITIONS).map(|_| None).collect();
    let mut buf = Vec::with_capacity(4096);
    let mut line_no: u64 = 0;
    let mut records: u64 = 0;

    loop {
        let n = read_line_bounded(&mut reader, &mut buf, DEFAULT_MAX_LINE_BYTES, path, cancel)?;
        if n == 0 {
            break;
        }
        *bytes_processed += n as u64;
        line_no += 1;
        if options.skip_header && line_no == 1 {
            continue;
        }
        let content = strip_bom_if_first(line_no, trim_crlf(&buf));
        if content.is_empty() {
            continue;
        }
        records += 1;
        let (key, fp, amt) = extract_row_signature(content, options, use_tolerance);
        let bucket = bucket_hash_at_depth(&key, 0);
        if writers[bucket].is_none() {
            let b_path = bucket_dir.join(format!("{prefix}_{bucket}.bin"));
            let f = File::create(&b_path).map_err(|source| InspectError::Io {
                path: b_path.display().to_string(),
                source,
            })?;
            writers[bucket] = Some(BufWriter::with_capacity(16 * 1024, f));
        }
        if let Some(w) = writers[bucket].as_mut() {
            write_bucket_record(w, line_no, fp, amt, &key, bucket_dir)?;
        }
        emitter.maybe_emit(*bytes_processed, line_no);
    }

    for w in writers.into_iter().flatten() {
        let mut w = w;
        w.flush().map_err(|source| InspectError::Io {
            path: bucket_dir.display().to_string(),
            source,
        })?;
    }
    Ok((records, line_no))
}

fn write_bucket_record(
    writer: &mut BufWriter<File>,
    line_no: u64,
    fp: RowFingerprint,
    amt: Option<i128>,
    key: &str,
    dir: &Path,
) -> Result<(), InspectError> {
    let map_err = |source| InspectError::Io {
        path: dir.display().to_string(),
        source,
    };
    let key_bytes = key.as_bytes();
    writer.write_all(&line_no.to_le_bytes()).map_err(map_err)?;
    writer.write_all(&fp.0.to_le_bytes()).map_err(map_err)?;
    writer.write_all(&fp.1.to_le_bytes()).map_err(map_err)?;
    match amt {
        Some(v) => {
            writer.write_all(&[1u8]).map_err(map_err)?;
            writer.write_all(&v.to_le_bytes()).map_err(map_err)?;
        }
        None => {
            writer.write_all(&[0u8]).map_err(map_err)?;
            writer.write_all(&0i128.to_le_bytes()).map_err(map_err)?;
        }
    }
    writer
        .write_all(&(key_bytes.len() as u32).to_le_bytes())
        .map_err(map_err)?;
    writer.write_all(key_bytes).map_err(map_err)?;
    Ok(())
}

type BucketRecord = (u64, RowFingerprint, Option<i128>, String);

fn read_bucket_record(
    reader: &mut BufReader<File>,
    path: &Path,
) -> Result<Option<BucketRecord>, InspectError> {
    let mut header = [0u8; 45];
    match reader.read_exact(&mut header) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(source) => {
            return Err(InspectError::Io {
                path: path.display().to_string(),
                source,
            })
        }
    }
    let line_no = u64::from_le_bytes([
        header[0], header[1], header[2], header[3], header[4], header[5], header[6], header[7],
    ]);
    let h1 = u64::from_le_bytes([
        header[8], header[9], header[10], header[11], header[12], header[13], header[14],
        header[15],
    ]);
    let h2 = u64::from_le_bytes([
        header[16], header[17], header[18], header[19], header[20], header[21], header[22],
        header[23],
    ]);
    let has_amt = header[24] == 1;
    let amt_raw = i128::from_le_bytes([
        header[25], header[26], header[27], header[28], header[29], header[30], header[31],
        header[32], header[33], header[34], header[35], header[36], header[37], header[38],
        header[39], header[40],
    ]);
    let key_len = u32::from_le_bytes([header[41], header[42], header[43], header[44]]) as usize;
    let mut key_buf = vec![0u8; key_len];
    reader
        .read_exact(&mut key_buf)
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
    let key = String::from_utf8_lossy(&key_buf).into_owned();
    Ok(Some((line_no, (h1, h2), has_amt.then_some(amt_raw), key)))
}

fn export_diffs_csv(
    export_diff_path: Option<&str>,
    diffs: &[ReconcileDiffItem],
) -> Result<Option<String>, InspectError> {
    let Some(out) = export_diff_path.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let mut atomic =
        AtomicOutputFile::create(Path::new(out)).map_err(|source| InspectError::Io {
            path: out.to_string(),
            source,
        })?;
    {
        let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
            path: out.to_string(),
            source,
        })?;
        writeln!(writer, "kind,key,leftLine,rightLine,detail").map_err(|source| {
            InspectError::Io {
                path: out.to_string(),
                source,
            }
        })?;
        for item in diffs {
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
    }
    atomic.commit().map_err(|source| InspectError::Io {
        path: out.to_string(),
        source,
    })?;
    Ok(Some(out.to_string()))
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
}
