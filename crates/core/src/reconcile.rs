use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::inspect::{for_each_delimited_field, InspectError};
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::rules::parse_decimal_scaled;

const DEFAULT_MAX_DIFFS: usize = 100;
/// 内存直算阈值（默认 2,000,000 键）；超过此阈值自动切换 16 路外排哈希分桶，突破单机内存上限。
const DEFAULT_MAX_KEYS: usize = 2_000_000;
const EXTERNAL_PARTITIONS: usize = 16;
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
    let max_keys = options.max_keys.unwrap_or(DEFAULT_MAX_KEYS).max(4);
    let tolerance_scaled = options
        .amount_tolerance
        .as_deref()
        .and_then(|s| parse_decimal_scaled(s.trim()))
        .map(i128::abs);
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    let est_keys = (left_file.metadata().map(|m| m.len() / 64).unwrap_or(0) as usize)
        .min(max_keys)
        .min(262_144);
    // 第一趟：流式扫描左侧文件，用紧凑 16 字节非加密双路指纹索引每条记录（降 CPU 5~10x 并节省内存）
    let mut left_index: HashMap<String, (u64, RowFingerprint, Option<i128>, bool)> =
        HashMap::with_capacity(est_keys);
    let mut left_reader = BufReader::with_capacity(256 * 1024, left_file);
    let mut buf = Vec::with_capacity(4096);
    let mut bytes_processed: u64 = 0;
    let mut left_line: u64 = 0;
    let mut left_records: u64 = 0;
    let mut overflowed_to_disk = false;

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
        if left_index.len() < max_keys || left_index.contains_key(&key) {
            left_index.insert(key, (left_line, row_hash, amount_val, false));
        } else {
            // 超过内存阈值，立即释放内存索引并切换 16 路外排哈希分桶对账
            overflowed_to_disk = true;
            break;
        }
        emitter.maybe_emit(bytes_processed, left_line);
    }

    if overflowed_to_disk {
        drop(left_index);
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
        identical: left_only_count == 0 && right_only_count == 0 && mismatch_count == 0,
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
    let mut diffs = Vec::new();

    for bucket in 0..EXTERNAL_PARTITIONS {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let l_path = temp.path.join(format!("left_{bucket}.bin"));
        let r_path = temp.path.join(format!("right_{bucket}.bin"));

        let mut bucket_map: HashMap<String, (u64, RowFingerprint, Option<i128>, bool)> =
            HashMap::new();
        if l_path.exists() {
            let mut reader = BufReader::with_capacity(
                64 * 1024,
                File::open(&l_path).map_err(|source| InspectError::Io {
                    path: l_path.display().to_string(),
                    source,
                })?,
            );
            while let Some((line_no, fp, amt, key)) = read_bucket_record(&mut reader, &l_path)? {
                bucket_map.insert(key, (line_no, fp, amt, false));
            }
        }

        if r_path.exists() {
            let mut reader = BufReader::with_capacity(
                64 * 1024,
                File::open(&r_path).map_err(|source| InspectError::Io {
                    path: r_path.display().to_string(),
                    source,
                })?,
            );
            while let Some((r_line, r_fp, r_amt, key)) = read_bucket_record(&mut reader, &r_path)? {
                match bucket_map.get_mut(&key) {
                    Some((l_line, l_fp, l_amt, seen)) => {
                        *seen = true;
                        let within_tolerance = match (tolerance_scaled, *l_amt, r_amt) {
                            (Some(tol), Some(la), Some(ra)) => (la - ra).abs() <= tol,
                            (None, _, _) => true,
                            _ => false,
                        };
                        if *l_fp == r_fp && within_tolerance {
                            matched_count += 1;
                        } else {
                            mismatch_count += 1;
                            if diffs.len() < max_diffs {
                                diffs.push(ReconcileDiffItem {
                                    kind: DiffKind::ValueMismatch,
                                    key,
                                    left_line: Some(*l_line),
                                    right_line: Some(r_line),
                                    detail: if *l_fp == r_fp {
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
                                right_line: Some(r_line),
                                detail: "仅存在于右侧文件".to_string(),
                            });
                        }
                    }
                }
            }
        }

        for (key, (l_line, _, _, seen)) in bucket_map {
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
        identical: left_only_count == 0 && right_only_count == 0 && mismatch_count == 0,
        key_limit_reached: false,
        elapsed_ms,
        exported_path,
        diffs,
    })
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
        if line_no.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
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
        let bucket = (fingerprint_bytes(key.as_bytes()).0 as usize) % EXTERNAL_PARTITIONS;
        if writers[bucket].is_none() {
            let b_path = bucket_dir.join(format!("{prefix}_{bucket}.bin"));
            let f = File::create(&b_path).map_err(|source| InspectError::Io {
                path: b_path.display().to_string(),
                source,
            })?;
            writers[bucket] = Some(BufWriter::with_capacity(32 * 1024, f));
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
    let mut writer = BufWriter::with_capacity(
        256 * 1024,
        File::create(out).map_err(|source| InspectError::Io {
            path: out.to_string(),
            source,
        })?,
    );
    writeln!(writer, "kind,key,leftLine,rightLine,detail").map_err(|source| InspectError::Io {
        path: out.to_string(),
        source,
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
    writer.flush().map_err(|source| InspectError::Io {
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
}
