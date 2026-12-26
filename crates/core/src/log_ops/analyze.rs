use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crate::inspect::InspectError;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::{
    build_error_fingerprint, detect_log_level, extract_line_timestamp, looks_like_exception_header,
    LogAnalyzeOptions, LogAnalyzeReport, LogErrorCluster, LogLevel, LogMinuteBucket,
    IO_BUF_CAPACITY, MAX_EVENT_SNIPPET_CHARS, MAX_STACK_LINES_PER_EVENT,
};

struct PendingEvent {
    timestamp: Option<String>,
    level: LogLevel,
    start_line: u64,
    start_offset: u64,
    first_line: String,
    exception_line: Option<String>,
    snippet: String,
    line_count: usize,
}

impl PendingEvent {
    fn push_continuation(&mut self, line: &str) {
        self.line_count += 1;
        if self.exception_line.is_none() && looks_like_exception_header(line) {
            self.exception_line = Some(line.trim().to_string());
        }
        if self.line_count <= MAX_STACK_LINES_PER_EVENT
            && self.snippet.len() < MAX_EVENT_SNIPPET_CHARS
        {
            self.snippet.push('\n');
            let remain = MAX_EVENT_SNIPPET_CHARS - self.snippet.len();
            if line.len() <= remain {
                self.snippet.push_str(line);
            } else {
                let mut end = remain;
                while end > 0 && !line.is_char_boundary(end) {
                    end -= 1;
                }
                self.snippet.push_str(&line[..end]);
                self.snippet.push_str("...");
            }
        }
    }
}

/// 单遍流式大日志诊断：统计分钟级 ERROR/WARN 尖峰与多行异常栈 TOP-N 聚合。
pub fn analyze_log_with_progress<F>(
    path: &Path,
    options: &LogAnalyzeOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<LogAnalyzeReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let started = Instant::now();
    let file_size_bytes = fs::metadata(path)
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();
    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut emitter = ProgressEmitter::new(file_size_bytes, on_progress);

    let mut buckets: BTreeMap<String, LogMinuteBucket> = BTreeMap::new();
    let mut clusters: HashMap<String, LogErrorCluster> = HashMap::new();

    let mut total_lines: u64 = 0;
    let mut total_events: u64 = 0;
    let mut error_events: u64 = 0;
    let mut warn_events: u64 = 0;
    let mut info_events: u64 = 0;
    let mut debug_events: u64 = 0;
    let mut multiline_events: u64 = 0;
    let mut first_timestamp: Option<String> = None;
    let mut last_timestamp: Option<String> = None;

    let mut flush_event = |ev: PendingEvent| {
        total_events += 1;
        if ev.line_count > 1 {
            multiline_events += 1;
        }
        match ev.level {
            LogLevel::Error => error_events += 1,
            LogLevel::Warn => warn_events += 1,
            LogLevel::Info => info_events += 1,
            LogLevel::Debug => debug_events += 1,
            LogLevel::Other => {}
        }

        if let Some(ref ts) = ev.timestamp {
            if first_timestamp.is_none() {
                first_timestamp = Some(ts.clone());
            }
            last_timestamp = Some(ts.clone());
            let minute = ts[..16].to_string();
            let entry = buckets
                .entry(minute.clone())
                .or_insert_with(|| LogMinuteBucket {
                    minute,
                    total_events: 0,
                    error_count: 0,
                    warn_count: 0,
                    info_count: 0,
                    first_error_line: None,
                    first_error_offset: None,
                });
            entry.total_events += 1;
            match ev.level {
                LogLevel::Error => {
                    entry.error_count += 1;
                    if entry.first_error_line.is_none() {
                        entry.first_error_line = Some(ev.start_line);
                        entry.first_error_offset = Some(ev.start_offset);
                    }
                }
                LogLevel::Warn => entry.warn_count += 1,
                LogLevel::Info => entry.info_count += 1,
                _ => {}
            }
        }

        if ev.level == LogLevel::Error || ev.exception_line.is_some() {
            let fp = build_error_fingerprint(&ev.first_line, ev.exception_line.as_deref());
            let ts_label = ev.timestamp.unwrap_or_else(|| "-".to_string());
            if let Some(existing) = clusters.get_mut(&fp) {
                existing.count += 1;
                existing.last_seen = ts_label;
            } else if clusters.len() < 4096 {
                clusters.insert(
                    fp.clone(),
                    LogErrorCluster {
                        fingerprint: fp,
                        count: 1,
                        first_seen: ts_label.clone(),
                        last_seen: ts_label,
                        sample_line: ev.start_line,
                        sample_offset: ev.start_offset,
                        sample_snippet: ev.snippet,
                    },
                );
            }
        }
    };

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut byte_offset: u64 = 0;
    let mut current: Option<PendingEvent> = None;

    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        raw.clear();
        let n = reader
            .read_until(b'\n', &mut raw)
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
        if n == 0 {
            break;
        }
        let line_start_offset = byte_offset;
        byte_offset += n as u64;
        total_lines += 1;

        let trimmed = raw.strip_suffix(b"\n").unwrap_or(&raw);
        let trimmed = trimmed.strip_suffix(b"\r").unwrap_or(trimmed);
        let text = String::from_utf8_lossy(trimmed);

        if let Some(ts) = extract_line_timestamp(&text) {
            if let Some(prev) = current.take() {
                flush_event(prev);
            }
            let level = detect_log_level(&text);
            let exc = if looks_like_exception_header(&text) {
                Some(text.trim().to_string())
            } else {
                None
            };
            let snippet = if text.len() > MAX_EVENT_SNIPPET_CHARS {
                let mut end = MAX_EVENT_SNIPPET_CHARS;
                while end > 0 && !text.is_char_boundary(end) {
                    end -= 1;
                }
                format!("{}...", &text[..end])
            } else {
                text.to_string()
            };
            current = Some(PendingEvent {
                timestamp: Some(ts),
                level,
                start_line: total_lines,
                start_offset: line_start_offset,
                first_line: text.into_owned(),
                exception_line: exc,
                snippet,
                line_count: 1,
            });
        } else if let Some(ref mut ev) = current {
            ev.push_continuation(&text);
        } else {
            let level = detect_log_level(&text);
            current = Some(PendingEvent {
                timestamp: None,
                level,
                start_line: total_lines,
                start_offset: line_start_offset,
                first_line: text.to_string(),
                exception_line: if looks_like_exception_header(&text) {
                    Some(text.trim().to_string())
                } else {
                    None
                },
                snippet: text.into_owned(),
                line_count: 1,
            });
        }

        emitter.maybe_emit(byte_offset, total_lines);
    }

    if let Some(last) = current.take() {
        flush_event(last);
    }

    let mut top_errors: Vec<LogErrorCluster> = clusters.into_values().collect();
    top_errors.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.sample_line.cmp(&b.sample_line))
    });
    top_errors.truncate(options.top_n.max(1));

    let minute_buckets: Vec<LogMinuteBucket> = buckets
        .into_values()
        .take(options.max_buckets.max(1))
        .collect();

    emitter.finish(file_size_bytes, total_lines);

    Ok(LogAnalyzeReport {
        path: path.display().to_string(),
        file_size_bytes,
        total_lines,
        total_events,
        error_events,
        warn_events,
        info_events,
        debug_events,
        multiline_events,
        first_timestamp,
        last_timestamp,
        minute_buckets,
        top_errors,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}
