use std::cmp::{Ordering as CmpOrdering, Reverse};
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::atomic::AtomicOutputFile;
use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::InspectError;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::matcher::{KeyBucket, MultisetMatcher, SideRow};
use super::{
    extract_row_signature, fingerprint_bytes, strip_bom_if_first, trim_crlf, DiffKind,
    ReconcileDiffItem, ReconcileOptions, ReconcileReport, RowFingerprint, EXTERNAL_PARTITIONS,
    MAX_SUB_PARTITION_DEPTH, SUB_PARTITION_THRESHOLD_BYTES, TEMP_DIR_SEQ,
};

/// 热点主键高基数不同值时的二级值指纹分区数：将单个超大热点桶按 `(key, fp)` 拆为 64 路子桶逐片抵消，
/// 确保即使单主键下存在数十万条完全不同的记录，峰值内存仍稳定在数 MB 级别。
const HOT_VALUE_PARTITIONS: usize = 64;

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
pub(super) fn reconcile_partitioned_external<F>(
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
    let r_size = fs::metadata(r_path).map(|m| m.len()).unwrap_or(0);
    let parent_max = l_size.max(r_size);
    if depth < MAX_SUB_PARTITION_DEPTH && parent_max > SUB_PARTITION_THRESHOLD_BYTES {
        let sub_dir = TempBucketDir::create()?;
        repartition_bucket_file(l_path, &sub_dir.path, "left", depth + 1, cancel)?;
        if r_path.exists() {
            repartition_bucket_file(r_path, &sub_dir.path, "right", depth + 1, cancel)?;
        }
        for sub in 0..EXTERNAL_PARTITIONS {
            let sl = sub_dir.path.join(format!("left_{sub}.bin"));
            let sr = sub_dir.path.join(format!("right_{sub}.bin"));
            if sl.exists() || sr.exists() {
                let child_max = fs::metadata(&sl)
                    .map(|m| m.len())
                    .unwrap_or(0)
                    .max(fs::metadata(&sr).map(|m| m.len()).unwrap_or(0));
                // 若子分桶体积未明显缩小（>= 父桶 80%，说明单热点主键倾斜），立即停止继续无意义递归
                let next_depth = if child_max * 5 >= parent_max * 4 {
                    MAX_SUB_PARTITION_DEPTH
                } else {
                    depth + 1
                };
                reconcile_bucket_pair(
                    &sl,
                    &sr,
                    next_depth,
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

    if depth >= MAX_SUB_PARTITION_DEPTH && parent_max > SUB_PARTITION_THRESHOLD_BYTES {
        return reconcile_hot_bucket_by_value_partition(
            l_path,
            r_path,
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
        );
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

    let (m, lo, ro, mm, dl, dr) = matcher.finalize(tolerance_scaled, max_diffs, diffs);
    *matched_count += m;
    *left_only_count += lo;
    *right_only_count += ro;
    *mismatch_count += mm;
    *duplicate_left_keys += dl;
    *duplicate_right_keys += dr;
    Ok(())
}

fn value_partition_hash(key: &str, fp: RowFingerprint) -> usize {
    let (kh1, kh2) = fingerprint_bytes(key.as_bytes());
    let mixed = kh1
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(fp.0)
        .wrapping_add(fp.1.rotate_left(17))
        .wrapping_add(kh2.rotate_left(31));
    (mixed as usize) % HOT_VALUE_PARTITIONS
}

/// 热点主键金额容差模式外排单路内存排序上限（16,384 条 ≈ 1~2 MiB），确保百万级同主键不同金额峰值 RSS 稳定 < 20 MiB。
const TOLERANCE_SORT_RUN_RECORDS: usize = 16_384;

#[derive(Default)]
struct UnmatchedKeySummary {
    count: u64,
    sample_lines: VecDeque<u64>,
    last_line: u64,
}

impl UnmatchedKeySummary {
    fn record(&mut self, real_line: Option<u64>, last_line: u64, count: u64, sample_cap: usize) {
        if count == 0 {
            return;
        }
        self.count += count;
        self.last_line = last_line;
        if let Some(line) = real_line {
            if self.sample_lines.len() < sample_cap {
                self.sample_lines.push_back(line);
            }
        }
    }

    fn pop_real_line(&mut self) -> Option<u64> {
        self.sample_lines.pop_front()
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct SortRecord {
    key: String,
    fp: RowFingerprint,
    amt: Option<i128>,
    line_no: u64,
}

impl SortRecord {
    fn cmp_order(&self, other: &Self) -> CmpOrdering {
        self.key
            .cmp(&other.key)
            .then_with(|| self.fp.cmp(&other.fp))
            // `Some(amt)` 升序排在 `None` 之前，便于双指针流式容差匹配
            .then_with(|| match (self.amt, other.amt) {
                (Some(a), Some(b)) => a.cmp(&b),
                (Some(_), None) => CmpOrdering::Less,
                (None, Some(_)) => CmpOrdering::Greater,
                (None, None) => CmpOrdering::Equal,
            })
            .then_with(|| self.line_no.cmp(&other.line_no))
    }
}

impl Ord for SortRecord {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        self.cmp_order(other)
    }
}

impl PartialOrd for SortRecord {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

#[derive(Eq, PartialEq)]
struct HeapItem {
    rec: SortRecord,
    run_idx: usize,
}

impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        self.rec
            .cmp(&other.rec)
            .then_with(|| self.run_idx.cmp(&other.run_idx))
    }
}

impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

/// 将单个热点分桶流式切分为多个内存有序归并段（每段 <= 16K 条，内存恒定数 MB）。
fn sort_bucket_into_runs(
    src_path: &Path,
    run_dir: &Path,
    prefix: &str,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<PathBuf>, InspectError> {
    if !src_path.exists() {
        return Ok(Vec::new());
    }
    let mut reader = BufReader::with_capacity(
        64 * 1024,
        File::open(src_path).map_err(|source| InspectError::Io {
            path: src_path.display().to_string(),
            source,
        })?,
    );
    let mut runs = Vec::new();
    let mut chunk: Vec<SortRecord> = Vec::with_capacity(TOLERANCE_SORT_RUN_RECORDS.min(4096));

    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let Some((line_no, fp, amt, key)) = read_bucket_record(&mut reader, src_path)? else {
            break;
        };
        chunk.push(SortRecord {
            key,
            fp,
            amt,
            line_no,
        });
        if chunk.len() >= TOLERANCE_SORT_RUN_RECORDS {
            runs.push(flush_sorted_run(&mut chunk, run_dir, prefix, runs.len())?);
        }
    }
    if !chunk.is_empty() {
        runs.push(flush_sorted_run(&mut chunk, run_dir, prefix, runs.len())?);
    }
    Ok(runs)
}

fn flush_sorted_run(
    chunk: &mut Vec<SortRecord>,
    run_dir: &Path,
    prefix: &str,
    idx: usize,
) -> Result<PathBuf, InspectError> {
    chunk.sort_unstable();
    let run_path = run_dir.join(format!("{prefix}_run_{idx}.bin"));
    let mut writer = BufWriter::with_capacity(
        32 * 1024,
        File::create(&run_path).map_err(|source| InspectError::Io {
            path: run_path.display().to_string(),
            source,
        })?,
    );
    for rec in chunk.drain(..) {
        write_bucket_record(
            &mut writer,
            rec.line_no,
            rec.fp,
            rec.amt,
            &rec.key,
            &run_path,
        )?;
    }
    writer.flush().map_err(|source| InspectError::Io {
        path: run_path.display().to_string(),
        source,
    })?;
    Ok(run_path)
}

/// k 路最小堆外部归并流迭代器：恒定低内存按 `(key, fp, amt, line_no)` 升序流式吐出记录。
struct SortedRunMerger {
    readers: Vec<(BufReader<File>, PathBuf)>,
    heap: BinaryHeap<Reverse<HeapItem>>,
    peeked: Option<SortRecord>,
}

impl SortedRunMerger {
    fn open(run_paths: Vec<PathBuf>) -> Result<Self, InspectError> {
        let mut readers = Vec::with_capacity(run_paths.len());
        let mut heap = BinaryHeap::with_capacity(run_paths.len());
        for (idx, path) in run_paths.into_iter().enumerate() {
            let mut reader = BufReader::with_capacity(
                16 * 1024,
                File::open(&path).map_err(|source| InspectError::Io {
                    path: path.display().to_string(),
                    source,
                })?,
            );
            if let Some((line_no, fp, amt, key)) = read_bucket_record(&mut reader, &path)? {
                heap.push(Reverse(HeapItem {
                    rec: SortRecord {
                        key,
                        fp,
                        amt,
                        line_no,
                    },
                    run_idx: idx,
                }));
            }
            readers.push((reader, path));
        }
        let mut merger = Self {
            readers,
            heap,
            peeked: None,
        };
        merger.advance()?;
        Ok(merger)
    }

    fn peek(&self) -> Option<&SortRecord> {
        self.peeked.as_ref()
    }

    fn take(&mut self) -> Result<Option<SortRecord>, InspectError> {
        let current = self.peeked.take();
        if current.is_some() {
            self.advance()?;
        }
        Ok(current)
    }

    fn advance(&mut self) -> Result<(), InspectError> {
        let Some(Reverse(item)) = self.heap.pop() else {
            self.peeked = None;
            return Ok(());
        };
        let (reader, path) = &mut self.readers[item.run_idx];
        if let Some((line_no, fp, amt, key)) = read_bucket_record(reader, path)? {
            self.heap.push(Reverse(HeapItem {
                rec: SortRecord {
                    key,
                    fp,
                    amt,
                    line_no,
                },
                run_idx: item.run_idx,
            }));
        }
        self.peeked = Some(item.rec);
        Ok(())
    }
}

/// 热点主键金额容差模式外部归并排序 + 流式双指针最优匹配：
/// 避免一次性将高基数热点金额集合加载到内存，严格保持峰值 RSS 在数 MB 级，
/// 且与 `optimal_tolerance_match` 数学上完全等价（1D 升序双指针最大基数匹配）。
#[allow(clippy::too_many_arguments)]
fn reconcile_tolerance_external_merge(
    l_path: &Path,
    r_path: &Path,
    tol: i128,
    sample_cap: usize,
    cancel: Option<&AtomicBool>,
    matched_count: &mut u64,
    unmatched_left: &mut HashMap<String, UnmatchedKeySummary>,
    unmatched_right: &mut HashMap<String, UnmatchedKeySummary>,
) -> Result<(), InspectError> {
    let run_dir = TempBucketDir::create()?;
    let l_runs = sort_bucket_into_runs(l_path, &run_dir.path, "tl", cancel)?;
    let r_runs = sort_bucket_into_runs(r_path, &run_dir.path, "tr", cancel)?;

    let mut left = SortedRunMerger::open(l_runs)?;
    let mut right = SortedRunMerger::open(r_runs)?;

    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        match (left.peek(), right.peek()) {
            (None, None) => break,
            (Some(_), None) => {
                if let Some(l) = left.take()? {
                    unmatched_left.entry(l.key).or_default().record(
                        Some(l.line_no),
                        l.line_no,
                        1,
                        sample_cap,
                    );
                }
            }
            (None, Some(_)) => {
                if let Some(r) = right.take()? {
                    unmatched_right.entry(r.key).or_default().record(
                        Some(r.line_no),
                        r.line_no,
                        1,
                        sample_cap,
                    );
                }
            }
            (Some(l), Some(r)) => {
                let group_cmp = l.key.cmp(&r.key).then_with(|| l.fp.cmp(&r.fp));
                match group_cmp {
                    CmpOrdering::Less => {
                        if let Some(l_rec) = left.take()? {
                            unmatched_left.entry(l_rec.key).or_default().record(
                                Some(l_rec.line_no),
                                l_rec.line_no,
                                1,
                                sample_cap,
                            );
                        }
                    }
                    CmpOrdering::Greater => {
                        if let Some(r_rec) = right.take()? {
                            unmatched_right.entry(r_rec.key).or_default().record(
                                Some(r_rec.line_no),
                                r_rec.line_no,
                                1,
                                sample_cap,
                            );
                        }
                    }
                    CmpOrdering::Equal => match (l.amt, r.amt) {
                        (Some(la), Some(ra)) => {
                            if (la - ra).abs() <= tol {
                                *matched_count += 1;
                                let _ = left.take()?;
                                let _ = right.take()?;
                            } else if la < ra {
                                if let Some(l_rec) = left.take()? {
                                    unmatched_left.entry(l_rec.key).or_default().record(
                                        Some(l_rec.line_no),
                                        l_rec.line_no,
                                        1,
                                        sample_cap,
                                    );
                                }
                            } else if let Some(r_rec) = right.take()? {
                                unmatched_right.entry(r_rec.key).or_default().record(
                                    Some(r_rec.line_no),
                                    r_rec.line_no,
                                    1,
                                    sample_cap,
                                );
                            }
                        }
                        (Some(_), None) => {
                            if let Some(l_rec) = left.take()? {
                                unmatched_left.entry(l_rec.key).or_default().record(
                                    Some(l_rec.line_no),
                                    l_rec.line_no,
                                    1,
                                    sample_cap,
                                );
                            }
                        }
                        (None, Some(_)) => {
                            if let Some(r_rec) = right.take()? {
                                unmatched_right.entry(r_rec.key).or_default().record(
                                    Some(r_rec.line_no),
                                    r_rec.line_no,
                                    1,
                                    sample_cap,
                                );
                            }
                        }
                        (None, None) => {
                            if let Some(l_rec) = left.take()? {
                                unmatched_left.entry(l_rec.key).or_default().record(
                                    Some(l_rec.line_no),
                                    l_rec.line_no,
                                    1,
                                    sample_cap,
                                );
                            }
                            if let Some(r_rec) = right.take()? {
                                unmatched_right.entry(r_rec.key).or_default().record(
                                    Some(r_rec.line_no),
                                    r_rec.line_no,
                                    1,
                                    sample_cap,
                                );
                            }
                        }
                    },
                }
            }
        }
    }
    Ok(())
}

/// 热点主键高基数二级值分区对账：
/// 1. 按 `(key, fp)` 将左右热点桶各拆成 64 路子桶（相同 key 且相同内容/非金额指纹必落入同一子桶）；
/// 2. 逐子桶在极小内存中抵消全部可匹配记录，仅将未匹配记录的计数与有界行号样本汇总到按 key 聚合的轻量结构；
/// 3. 对每个 key 的剩余未匹配记录配对为 `ValueMismatch`，尾差计为 `LeftOnly` / `RightOnly`。
#[allow(clippy::too_many_arguments)]
fn reconcile_hot_bucket_by_value_partition(
    l_path: &Path,
    r_path: &Path,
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
    let sub_dir = TempBucketDir::create()?;
    let mut key_totals: HashMap<String, (u64, u64)> = HashMap::new();

    spill_hot_side_by_value(
        l_path,
        &sub_dir.path,
        "vleft",
        true,
        &mut key_totals,
        cancel,
    )?;
    spill_hot_side_by_value(
        r_path,
        &sub_dir.path,
        "vright",
        false,
        &mut key_totals,
        cancel,
    )?;

    for (l_cnt, r_cnt) in key_totals.values() {
        if *l_cnt > 1 {
            *duplicate_left_keys += *l_cnt - 1;
        }
        if *r_cnt > 1 {
            *duplicate_right_keys += *r_cnt - 1;
        }
    }
    drop(key_totals);

    let sample_cap = max_diffs.max(1);
    let mut unmatched_left: HashMap<String, UnmatchedKeySummary> = HashMap::new();
    let mut unmatched_right: HashMap<String, UnmatchedKeySummary> = HashMap::new();

    for sub in 0..HOT_VALUE_PARTITIONS {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let vl = sub_dir.path.join(format!("vleft_{sub}.bin"));
        let vr = sub_dir.path.join(format!("vright_{sub}.bin"));
        if !vl.exists() && !vr.exists() {
            continue;
        }

        if let Some(tol) = tolerance_scaled {
            // 金额容差模式走磁盘外部归并排序 + 流式双指针匹配，杜绝同主键高基数不同金额撑爆 RSS
            reconcile_tolerance_external_merge(
                &vl,
                &vr,
                tol,
                sample_cap,
                cancel,
                matched_count,
                &mut unmatched_left,
                &mut unmatched_right,
            )?;
            let _ = fs::remove_file(&vl);
            let _ = fs::remove_file(&vr);
            continue;
        }

        let mut left_buckets: HashMap<String, KeyBucket> = HashMap::new();
        if vl.exists() {
            let mut reader = BufReader::with_capacity(
                64 * 1024,
                File::open(&vl).map_err(|source| InspectError::Io {
                    path: vl.display().to_string(),
                    source,
                })?,
            );
            while let Some((line_no, fp, amt, key)) = read_bucket_record(&mut reader, &vl)? {
                left_buckets
                    .entry(key)
                    .or_default()
                    .insert(SideRow { line_no, fp, amt });
            }
        }

        if vr.exists() {
            let mut reader = BufReader::with_capacity(
                64 * 1024,
                File::open(&vr).map_err(|source| InspectError::Io {
                    path: vr.display().to_string(),
                    source,
                })?,
            );
            while let Some((line_no, fp, _amt, key)) = read_bucket_record(&mut reader, &vr)? {
                if let Some(lb) = left_buckets.get_mut(&key) {
                    if lb.consume_exact_fp(fp) {
                        *matched_count += 1;
                        continue;
                    }
                }
                unmatched_right.entry(key).or_default().record(
                    Some(line_no),
                    line_no,
                    1,
                    sample_cap,
                );
            }
        }

        for (key, lb) in left_buckets {
            if lb.total_count == 0 {
                continue;
            }
            let summary = unmatched_left.entry(key).or_default();
            for (_, amt_bucket) in lb.by_fp {
                for group in amt_bucket.into_groups() {
                    for (real_line, last_line, cnt) in group.into_remaining_lines() {
                        summary.record(real_line, last_line, cnt, sample_cap);
                    }
                }
            }
        }

        let _ = fs::remove_file(&vl);
        let _ = fs::remove_file(&vr);
    }

    // 阶段 C：所有已精确/容差匹配的行均已抵消，同一 key 下的剩余左右记录一一配对为 ValueMismatch
    let mismatch_detail = if tolerance_scaled.is_some() {
        "同主键但字段内容不一致或金额超出容差"
    } else {
        "同主键但字段内容不一致"
    };
    for (key, mut r_sum) in unmatched_right {
        if r_sum.count == 0 {
            continue;
        }
        if let Some(l_sum) = unmatched_left.get_mut(&key) {
            let mm = l_sum.count.min(r_sum.count);
            if mm > 0 {
                *mismatch_count += mm;
                l_sum.count -= mm;
                r_sum.count -= mm;
                let to_emit = (mm as usize).min(max_diffs.saturating_sub(diffs.len()));
                let mut emitted = 0u64;
                for _ in 0..to_emit {
                    match (l_sum.pop_real_line(), r_sum.pop_real_line()) {
                        (Some(ll), Some(rl)) => {
                            diffs.push(ReconcileDiffItem {
                                kind: DiffKind::ValueMismatch,
                                key: key.clone(),
                                left_line: Some(ll),
                                right_line: Some(rl),
                                detail: mismatch_detail.to_string(),
                            });
                            emitted += 1;
                        }
                        _ => break,
                    }
                }
                let agg_rem = mm.saturating_sub(emitted);
                if agg_rem > 0 && (emitted as usize) < to_emit && diffs.len() < max_diffs {
                    diffs.push(ReconcileDiffItem {
                        kind: DiffKind::ValueMismatch,
                        key: key.clone(),
                        left_line: Some(l_sum.last_line),
                        right_line: Some(r_sum.last_line),
                        detail: format!(
                            "{mismatch_detail}（同内容重复记录聚合 {agg_rem} 条，含左第 {} 行 / 右第 {} 行）",
                            l_sum.last_line, r_sum.last_line
                        ),
                    });
                }
            }
        }
        if r_sum.count > 0 {
            *right_only_count += r_sum.count;
            let rem = r_sum.count;
            let to_emit = (rem as usize).min(max_diffs.saturating_sub(diffs.len()));
            let mut emitted = 0u64;
            for _ in 0..to_emit {
                let Some(rl) = r_sum.pop_real_line() else {
                    break;
                };
                diffs.push(ReconcileDiffItem {
                    kind: DiffKind::RightOnly,
                    key: key.clone(),
                    left_line: None,
                    right_line: Some(rl),
                    detail: "仅存在于右侧文件（重复主键多出记录）".to_string(),
                });
                emitted += 1;
            }
            let agg_rem = rem.saturating_sub(emitted);
            if agg_rem > 0 && (emitted as usize) < to_emit && diffs.len() < max_diffs {
                diffs.push(ReconcileDiffItem {
                    kind: DiffKind::RightOnly,
                    key: key.clone(),
                    left_line: None,
                    right_line: Some(r_sum.last_line),
                    detail: format!(
                        "仅存在于右侧文件（同内容重复记录聚合 {agg_rem} 条，含第 {} 行）",
                        r_sum.last_line
                    ),
                });
            }
        }
    }

    for (key, mut l_sum) in unmatched_left {
        if l_sum.count == 0 {
            continue;
        }
        *left_only_count += l_sum.count;
        let rem = l_sum.count;
        let to_emit = (rem as usize).min(max_diffs.saturating_sub(diffs.len()));
        let mut emitted = 0u64;
        for _ in 0..to_emit {
            let Some(ll) = l_sum.pop_real_line() else {
                break;
            };
            diffs.push(ReconcileDiffItem {
                kind: DiffKind::LeftOnly,
                key: key.clone(),
                left_line: Some(ll),
                right_line: None,
                detail: "仅存在于左侧文件".to_string(),
            });
            emitted += 1;
        }
        let agg_rem = rem.saturating_sub(emitted);
        if agg_rem > 0 && (emitted as usize) < to_emit && diffs.len() < max_diffs {
            diffs.push(ReconcileDiffItem {
                kind: DiffKind::LeftOnly,
                key: key.clone(),
                left_line: Some(l_sum.last_line),
                right_line: None,
                detail: format!(
                    "仅存在于左侧文件（同内容重复记录聚合 {agg_rem} 条，含第 {} 行）",
                    l_sum.last_line
                ),
            });
        }
    }

    Ok(())
}

fn spill_hot_side_by_value(
    src_path: &Path,
    dest_dir: &Path,
    prefix: &str,
    is_left: bool,
    key_totals: &mut HashMap<String, (u64, u64)>,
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
        (0..HOT_VALUE_PARTITIONS).map(|_| None).collect();
    while let Some((line_no, fp, amt, key)) = read_bucket_record(&mut reader, src_path)? {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let entry = key_totals.entry(key.clone()).or_insert((0, 0));
        if is_left {
            entry.0 += 1;
        } else {
            entry.1 += 1;
        }
        let b = value_partition_hash(&key, fp);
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

pub(super) fn export_diffs_csv(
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn hot_bucket_value_partition_reconciles_exact_and_tolerance_accurately() {
        let dir = tempdir().unwrap();
        let l_bin = dir.path().join("hot_left.bin");
        let r_bin = dir.path().join("hot_right.bin");

        {
            let mut lw = BufWriter::new(File::create(&l_bin).unwrap());
            let mut rw = BufWriter::new(File::create(&r_bin).unwrap());
            // 1000 条精确相同 + 500 条值差异 + 200 条左多 + 100 条右多
            for i in 0..1000u64 {
                let fp = fingerprint_bytes(format!("SAME_{i}").as_bytes());
                write_bucket_record(&mut lw, i + 2, fp, Some(100), "HOT", &l_bin).unwrap();
                write_bucket_record(&mut rw, i + 2, fp, Some(100), "HOT", &r_bin).unwrap();
            }
            for i in 0..500u64 {
                let lfp = fingerprint_bytes(format!("DIFF_L_{i}").as_bytes());
                let rfp = fingerprint_bytes(format!("DIFF_R_{i}").as_bytes());
                write_bucket_record(&mut lw, 2000 + i, lfp, Some(100), "HOT", &l_bin).unwrap();
                write_bucket_record(&mut rw, 2000 + i, rfp, Some(200), "HOT", &r_bin).unwrap();
            }
            for i in 0..200u64 {
                let lfp = fingerprint_bytes(format!("ONLY_L_{i}").as_bytes());
                write_bucket_record(&mut lw, 5000 + i, lfp, Some(100), "HOT", &l_bin).unwrap();
            }
            for i in 0..100u64 {
                let rfp = fingerprint_bytes(format!("ONLY_R_{i}").as_bytes());
                write_bucket_record(&mut rw, 6000 + i, rfp, Some(100), "HOT", &r_bin).unwrap();
            }
            lw.flush().unwrap();
            rw.flush().unwrap();
        }

        let (mut m, mut lo, mut ro, mut mm, mut dl, mut dr) = (0, 0, 0, 0, 0, 0);
        let mut diffs = Vec::new();
        reconcile_hot_bucket_by_value_partition(
            &l_bin, &r_bin, None, 10, None, &mut m, &mut lo, &mut ro, &mut mm, &mut dl, &mut dr,
            &mut diffs,
        )
        .unwrap();

        // 1000 相同；剩余左 700 与右 600 配对出 600 mismatch + 100 left_only
        assert_eq!(m, 1000);
        assert_eq!(mm, 600);
        assert_eq!(lo, 100);
        assert_eq!(ro, 0);
        assert_eq!(dl, 1699);
        assert_eq!(dr, 1599);
        assert_eq!(diffs.len(), 10);
        // 确认每条 diff 的左行号彼此不同，不重复指向首行
        let unique_left_lines: std::collections::HashSet<u64> =
            diffs.iter().filter_map(|d| d.left_line).collect();
        assert_eq!(unique_left_lines.len(), 10);
    }
}
