use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crate::atomic::AtomicOutputFile;
use crate::bounded_read::{read_line_bounded, skip_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::InspectError;
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::{
    detect_log_level, extract_line_timestamp, normalize_query_time, LogTimeSliceOptions,
    LogTimeSliceReport, LogTraceExtractOptions, LogTraceExtractReport, IO_BUF_CAPACITY,
    MAX_STACK_LINES_PER_EVENT,
};

/// 在文件给定字节位置向后寻找第一条带时间戳的日志行，返回 `(行起止偏移, 时间戳)`。
fn seek_next_timestamped_line(
    file: &mut File,
    source_path: &Path,
    offset: u64,
    file_len: u64,
    cancel: Option<&AtomicBool>,
) -> Result<Option<(u64, String)>, InspectError> {
    if offset >= file_len {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(offset))
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut pos = offset;
    let mut buf = Vec::with_capacity(4096);

    // 若不是从文件头开始，先零分配有界丢弃当前残缺行
    if offset > 0 {
        let skipped = skip_line_bounded(&mut reader, DEFAULT_MAX_LINE_BYTES, source_path, cancel)?;
        if skipped == 0 {
            return Ok(None);
        }
        pos += skipped as u64;
    }

    // 最多向前探查 512 行以跳过多行异常堆栈
    for _ in 0..512 {
        let n = read_line_bounded(
            &mut reader,
            &mut buf,
            DEFAULT_MAX_LINE_BYTES,
            source_path,
            cancel,
        )?;
        if n == 0 {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&buf);
        if let Some(ts) = extract_line_timestamp(&text) {
            return Ok(Some((pos, ts)));
        }
        pos += n as u64;
    }
    Ok(None)
}

/// 在有序大日志中二分查找第一个时间戳 >= `target_ts` 的字节偏移。
fn binary_search_time_offset(
    file: &mut File,
    source_path: &Path,
    file_len: u64,
    target_ts: &str,
    cancel: Option<&AtomicBool>,
) -> Result<Option<u64>, InspectError> {
    let Some((first_off, first_ts)) =
        seek_next_timestamped_line(file, source_path, 0, file_len, cancel)?
    else {
        return Ok(None);
    };
    if first_ts.as_str() >= target_ts {
        return Ok(Some(first_off));
    }

    let mut lo: u64 = 0;
    let mut hi: u64 = file_len;
    let mut best: u64 = file_len;

    while hi.saturating_sub(lo) > 64 * 1024 {
        let mid = lo + (hi - lo) / 2;
        match seek_next_timestamped_line(file, source_path, mid, file_len, cancel)? {
            Some((line_off, ts)) => {
                if ts.as_str() >= target_ts {
                    best = line_off;
                    hi = mid;
                } else {
                    lo = line_off.saturating_add(1).max(mid);
                }
            }
            None => {
                hi = mid;
            }
        }
    }

    // 在缩小后的 64KB 窗口内精确线性定位
    file.seek(SeekFrom::Start(lo))
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut pos = lo;
    let mut buf = Vec::with_capacity(4096);
    if lo > 0 {
        let skipped = skip_line_bounded(&mut reader, DEFAULT_MAX_LINE_BYTES, source_path, cancel)?;
        pos += skipped as u64;
    }
    while pos < best {
        let n = read_line_bounded(
            &mut reader,
            &mut buf,
            DEFAULT_MAX_LINE_BYTES,
            source_path,
            cancel,
        )?;
        if n == 0 {
            break;
        }
        let text = String::from_utf8_lossy(&buf);
        if let Some(ts) = extract_line_timestamp(&text) {
            if ts.as_str() >= target_ts {
                return Ok(Some(pos));
            }
        }
        pos += n as u64;
    }
    Ok(Some(best))
}

/// 时间窗二分切片：O(log N) 毫秒级定位有序大日志起止字节并流式导出。
pub fn slice_log_by_time_with_progress<F>(
    source_path: &Path,
    output_path: &Path,
    options: &LogTimeSliceOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<LogTimeSliceReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let start_ts = normalize_query_time(&options.start_time, false);
    let end_ts = normalize_query_time(&options.end_time, true);
    if start_ts.is_empty() || end_ts.is_empty() {
        return Err(InspectError::InvalidOption(
            "起止时间不能为空（例如 2026-12-26 02:10:00）".to_string(),
        ));
    }
    if start_ts > end_ts {
        return Err(InspectError::InvalidOption(
            "起始时间不能晚于结束时间".to_string(),
        ));
    }

    let started = Instant::now();
    let file_len = fs::metadata(source_path)
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?
        .len();

    let mut file = File::open(source_path).map_err(|source| InspectError::Io {
        path: source_path.display().to_string(),
        source,
    })?;

    let mut used_binary_search = false;
    let start_offset = if !options.force_linear && file_len > 128 * 1024 {
        match binary_search_time_offset(&mut file, source_path, file_len, &start_ts, cancel)? {
            Some(off) => {
                used_binary_search = true;
                off
            }
            None => 0,
        }
    } else {
        0
    };

    file.seek(SeekFrom::Start(start_offset))
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
    ensure_distinct_io_paths(&[source_path], &[output_path])?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut atomic = AtomicOutputFile::create(output_path).map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    let mut emitter =
        ProgressEmitter::new(file_len.saturating_sub(start_offset).max(1), on_progress);

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut pos = start_offset;
    let mut end_offset = start_offset;
    let mut matched_lines: u64 = 0;
    let mut output_bytes: u64 = 0;
    let mut in_window = false;

    {
        let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
            path: output_path.display().to_string(),
            source,
        })?;

        loop {
            if is_cancelled(cancel) {
                return Err(InspectError::Cancelled);
            }
            let n = read_line_bounded(
                &mut reader,
                &mut raw,
                DEFAULT_MAX_LINE_BYTES,
                source_path,
                cancel,
            )?;
            if n == 0 {
                break;
            }
            let text = String::from_utf8_lossy(&raw);
            if let Some(ts) = extract_line_timestamp(&text) {
                if ts.as_str() < start_ts.as_str() {
                    pos += n as u64;
                    continue;
                }
                if ts.as_str() > end_ts.as_str() {
                    end_offset = pos;
                    break;
                }
                in_window = true;
            }
            pos += n as u64;
            if in_window {
                writer.write_all(&raw).map_err(|source| InspectError::Io {
                    path: output_path.display().to_string(),
                    source,
                })?;
                matched_lines += 1;
                output_bytes += n as u64;
                end_offset = pos;
            }

            emitter.maybe_emit(pos.saturating_sub(start_offset), matched_lines);
        }
    }

    atomic.commit().map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    emitter.finish(file_len.saturating_sub(start_offset).max(1), matched_lines);

    Ok(LogTimeSliceReport {
        source_path: source_path.display().to_string(),
        output_path: output_path.display().to_string(),
        used_binary_search,
        start_byte_offset: start_offset,
        end_byte_offset: end_offset,
        matched_lines,
        output_bytes,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// 链路抽丝：以多行日志事件为单位，按 traceId/关键词/级别流式抽取完整日志。
pub fn extract_log_trace_with_progress<F>(
    source_path: &Path,
    output_path: &Path,
    options: &LogTraceExtractOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<LogTraceExtractReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let needles: Vec<String> = options
        .keywords
        .iter()
        .map(|k| k.trim())
        .filter(|k| !k.is_empty())
        .map(|k| {
            if options.ignore_case {
                k.to_lowercase()
            } else {
                k.to_string()
            }
        })
        .collect();
    if needles.is_empty() && options.levels.is_empty() {
        return Err(InspectError::InvalidOption(
            "请至少指定一个关键词（如 traceId）或日志级别".to_string(),
        ));
    }

    let started = Instant::now();
    let total_bytes = fs::metadata(source_path)
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?
        .len();
    let file = File::open(source_path).map_err(|source| InspectError::Io {
        path: source_path.display().to_string(),
        source,
    })?;
    ensure_distinct_io_paths(&[source_path], &[output_path])?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut atomic = AtomicOutputFile::create(output_path).map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut event_buf: Vec<Vec<u8>> = Vec::with_capacity(32);
    let mut event_matched = false;
    let mut event_level_ok = true;

    let mut scanned_lines: u64 = 0;
    let mut matched_events: u64 = 0;
    let mut written_lines: u64 = 0;
    let mut processed_bytes: u64 = 0;

    let line_hits_needle = |text: &str| -> bool {
        if needles.is_empty() {
            return true;
        }
        if options.ignore_case {
            let lower = text.to_lowercase();
            needles.iter().any(|n| lower.contains(n))
        } else {
            needles.iter().any(|n| text.contains(n))
        }
    };

    let flush_buf = |buf: &mut Vec<Vec<u8>>,
                     matched: bool,
                     level_ok: bool,
                     writer: &mut BufWriter<File>,
                     matched_events: &mut u64,
                     written_lines: &mut u64|
     -> Result<bool, InspectError> {
        if !buf.is_empty() && matched && level_ok {
            for line in buf.iter() {
                writer.write_all(line).map_err(|source| InspectError::Io {
                    path: output_path.display().to_string(),
                    source,
                })?;
                *written_lines += 1;
            }
            *matched_events += 1;
            buf.clear();
            if options.max_events > 0 && *matched_events >= options.max_events {
                return Ok(true);
            }
        } else {
            buf.clear();
        }
        Ok(false)
    };

    {
        let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
            path: output_path.display().to_string(),
            source,
        })?;

        loop {
            if is_cancelled(cancel) {
                return Err(InspectError::Cancelled);
            }
            let n = read_line_bounded(
                &mut reader,
                &mut raw,
                DEFAULT_MAX_LINE_BYTES,
                source_path,
                cancel,
            )?;
            if n == 0 {
                break;
            }
            processed_bytes += n as u64;
            scanned_lines += 1;

            let text = String::from_utf8_lossy(&raw);
            let is_new_event = extract_line_timestamp(&text).is_some();

            if is_new_event {
                if flush_buf(
                    &mut event_buf,
                    event_matched,
                    event_level_ok,
                    writer,
                    &mut matched_events,
                    &mut written_lines,
                )? {
                    break;
                }
                event_level_ok =
                    options.levels.is_empty() || options.levels.contains(&detect_log_level(&text));
                event_matched = line_hits_needle(&text);
                event_buf.push(raw.clone());
            } else {
                if event_buf.is_empty() {
                    event_level_ok = options.levels.is_empty()
                        || options.levels.contains(&detect_log_level(&text));
                }
                if !event_matched && line_hits_needle(&text) {
                    event_matched = true;
                }
                if event_buf.len() < MAX_STACK_LINES_PER_EVENT {
                    event_buf.push(raw.clone());
                }
            }

            emitter.maybe_emit(processed_bytes, scanned_lines);
        }

        let _ = flush_buf(
            &mut event_buf,
            event_matched,
            event_level_ok,
            writer,
            &mut matched_events,
            &mut written_lines,
        )?;
    }

    atomic.commit().map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    emitter.finish(total_bytes, scanned_lines);

    Ok(LogTraceExtractReport {
        source_path: source_path.display().to_string(),
        output_path: output_path.display().to_string(),
        scanned_lines,
        matched_events,
        written_lines,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}
