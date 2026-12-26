use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::atomic::AtomicOutputFile;
use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::InspectError;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::matcher::{MultisetMatcher, SideRow};
use super::{
    extract_row_signature, fingerprint_bytes, strip_bom_if_first, trim_crlf, ReconcileDiffItem,
    ReconcileOptions, ReconcileReport, RowFingerprint, EXTERNAL_PARTITIONS,
    MAX_SUB_PARTITION_DEPTH, SUB_PARTITION_THRESHOLD_BYTES, TEMP_DIR_SEQ,
};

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
