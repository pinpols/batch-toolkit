//! 运维大日志流式分析与毫秒级二分切片引擎（O(单条日志事件) 常驻内存）：
//! 1. 单遍流式诊断：分钟级 ERROR/WARN/INFO 尖峰时间桶 + 多行异常栈聚合与 TOP-N 异常指纹排行
//! 2. 时间窗二分切片：基于文件字节偏移的 O(log N) 二分查找，几十 GB 日志毫秒定位起止区间并流式导出
//! 3. 链路抽丝：按 traceId / jobInstanceId / 线程名 / 多关键词流式抽取完整多行日志事件（保留异常堆栈）

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::atomic::AtomicOutputFile;
use crate::inspect::InspectError;
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

const IO_BUF_CAPACITY: usize = 256 * 1024;
const MAX_EVENT_SNIPPET_CHARS: usize = 1200;
const MAX_STACK_LINES_PER_EVENT: usize = 500;

/// 日志级别枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Other,
}

/// 大日志诊断配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogAnalyzeOptions {
    /// 返回异常指纹 TOP-N 上限（默认 20）。
    #[serde(default = "default_top_n")]
    pub top_n: usize,
    /// 最大返回分钟桶数量（默认 1440，覆盖 24 小时）。
    #[serde(default = "default_max_buckets")]
    pub max_buckets: usize,
}

impl Default for LogAnalyzeOptions {
    fn default() -> Self {
        Self {
            top_n: default_top_n(),
            max_buckets: default_max_buckets(),
        }
    }
}

fn default_top_n() -> usize {
    20
}

fn default_max_buckets() -> usize {
    1440
}

/// 分钟级日志级别尖峰统计桶。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogMinuteBucket {
    /// 分钟键（`YYYY-MM-DD HH:MM`）。
    pub minute: String,
    pub total_events: u64,
    pub error_count: u64,
    pub warn_count: u64,
    pub info_count: u64,
    pub first_error_line: Option<u64>,
    pub first_error_offset: Option<u64>,
}

/// 多行异常栈聚合指纹项。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogErrorCluster {
    pub fingerprint: String,
    pub count: u64,
    pub first_seen: String,
    pub last_seen: String,
    pub sample_line: u64,
    pub sample_offset: u64,
    pub sample_snippet: String,
}

/// 大日志诊断报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogAnalyzeReport {
    pub path: String,
    pub file_size_bytes: u64,
    pub total_lines: u64,
    pub total_events: u64,
    pub error_events: u64,
    pub warn_events: u64,
    pub info_events: u64,
    pub debug_events: u64,
    pub multiline_events: u64,
    pub first_timestamp: Option<String>,
    pub last_timestamp: Option<String>,
    pub minute_buckets: Vec<LogMinuteBucket>,
    pub top_errors: Vec<LogErrorCluster>,
    pub elapsed_ms: u64,
}

/// 时间窗二分切片配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogTimeSliceOptions {
    /// 起始时间前缀（如 `2026-12-26 02:10:00` 或 `2026-12-26 02:10`）。
    pub start_time: String,
    /// 结束时间前缀（含，如 `2026-12-26 02:15:59`）。
    pub end_time: String,
    /// 是否强制顺序扫描（默认 false，优先使用 O(log N) 文件字节二分查找）。
    #[serde(default)]
    pub force_linear: bool,
}

/// 时间窗切片报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogTimeSliceReport {
    pub source_path: String,
    pub output_path: String,
    pub used_binary_search: bool,
    pub start_byte_offset: u64,
    pub end_byte_offset: u64,
    pub matched_lines: u64,
    pub output_bytes: u64,
    pub elapsed_ms: u64,
}

/// 链路抽丝配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogTraceExtractOptions {
    /// 关键词列表（traceId / jobInstanceId / 线程名等，OR 匹配）。
    pub keywords: Vec<String>,
    #[serde(default)]
    pub ignore_case: bool,
    /// 可选：仅保留这些级别（空表示不过滤级别）。
    #[serde(default)]
    pub levels: Vec<LogLevel>,
    /// 可选：最大抽取事件数（0 表示不限制）。
    #[serde(default)]
    pub max_events: u64,
}

/// 链路抽丝报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogTraceExtractReport {
    pub source_path: String,
    pub output_path: String,
    pub scanned_lines: u64,
    pub matched_events: u64,
    pub written_lines: u64,
    pub elapsed_ms: u64,
}

/// 快速零分配识别行首时间戳（支持 `YYYY-MM-DD HH:MM:SS`、`YYYY/MM/DD HH:MM:SS`、`YYYY-MM-DDTHH:MM:SS`，允许前导 `[`）。
/// 返回归一化为 `YYYY-MM-DD HH:MM:SS` 的 19 字节字符串（便于字典序比较）。
pub fn extract_line_timestamp(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let start = if bytes.first() == Some(&b'[') { 1 } else { 0 };
    if bytes.len() < start + 19 {
        return None;
    }
    let s = &bytes[start..start + 19];
    let is_digit = |b: u8| b.is_ascii_digit();
    if !(is_digit(s[0])
        && is_digit(s[1])
        && is_digit(s[2])
        && is_digit(s[3])
        && (s[4] == b'-' || s[4] == b'/')
        && is_digit(s[5])
        && is_digit(s[6])
        && (s[7] == b'-' || s[7] == b'/')
        && is_digit(s[8])
        && is_digit(s[9])
        && (s[10] == b' ' || s[10] == b'T')
        && is_digit(s[11])
        && is_digit(s[12])
        && s[13] == b':'
        && is_digit(s[14])
        && is_digit(s[15])
        && s[16] == b':'
        && is_digit(s[17])
        && is_digit(s[18]))
    {
        return None;
    }
    let mut out = [0u8; 19];
    out.copy_from_slice(s);
    out[4] = b'-';
    out[7] = b'-';
    out[10] = b' ';
    String::from_utf8(out.to_vec()).ok()
}

fn normalize_query_time(input: &str, is_end: bool) -> String {
    let clean: String = input
        .trim()
        .replace(['/', 'T'], " ")
        .chars()
        .take(19)
        .collect();
    // 还原日期中的 `-`
    let mut chars: Vec<char> = clean.chars().collect();
    if chars.len() >= 5 && chars[4] == ' ' {
        chars[4] = '-';
    }
    if chars.len() >= 8 && chars[7] == ' ' {
        chars[7] = '-';
    }
    let s: String = chars.into_iter().collect();
    if s.len() >= 19 {
        s[..19].to_string()
    } else if s.len() == 16 {
        format!("{}:{}", s, if is_end { "59" } else { "00" })
    } else {
        s
    }
}

fn detect_log_level(line: &str) -> LogLevel {
    // 仅扫描行首 160 字节以保持 O(1) 热路径开销
    let head = if line.len() > 160 {
        let mut end = 160;
        while end > 0 && !line.is_char_boundary(end) {
            end -= 1;
        }
        &line[..end]
    } else {
        line
    };
    if head.contains("ERROR") || head.contains("FATAL") || head.contains("SEVERE") {
        LogLevel::Error
    } else if head.contains("WARN") {
        LogLevel::Warn
    } else if head.contains("INFO") {
        LogLevel::Info
    } else if head.contains("DEBUG") || head.contains("TRACE") {
        LogLevel::Debug
    } else {
        LogLevel::Other
    }
}

/// 归一化异常消息/堆栈首行，去除数字、UUID、十六进制地址，生成稳定指纹。
fn build_error_fingerprint(first_line: &str, exception_line: Option<&str>) -> String {
    let raw = exception_line.unwrap_or(first_line);
    // 去掉行首时间戳与常见方括号线程信息
    let trimmed = if raw.len() > 24 && extract_line_timestamp(raw).is_some() {
        raw[19..].trim_start()
    } else {
        raw.trim()
    };

    let mut out = String::with_capacity(trimmed.len().min(140));
    let mut prev_num = false;
    for ch in trimmed.chars() {
        if out.len() >= 120 {
            break;
        }
        if ch.is_ascii_digit() {
            if !prev_num {
                out.push('#');
                prev_num = true;
            }
        } else {
            prev_num = false;
            out.push(ch);
        }
    }
    let fp = out.trim();
    if fp.is_empty() {
        "UNKNOWN_ERROR".to_string()
    } else {
        fp.to_string()
    }
}

fn looks_like_exception_header(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("Caused by:")
        || t.contains("Exception:")
        || t.contains("Error:")
        || t.contains("panic:")
}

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

/// 在文件给定字节位置向后寻找第一条带时间戳的日志行，返回 `(行起止偏移, 时间戳)`。
fn seek_next_timestamped_line(
    file: &mut File,
    offset: u64,
    file_len: u64,
) -> std::io::Result<Option<(u64, String)>> {
    if offset >= file_len {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut pos = offset;
    let mut buf = Vec::with_capacity(4096);

    // 若不是从文件头开始，先丢弃当前残缺行
    if offset > 0 {
        let skipped = reader.read_until(b'\n', &mut buf)?;
        if skipped == 0 {
            return Ok(None);
        }
        pos += skipped as u64;
    }

    // 最多向前探查 512 行以跳过多行异常堆栈
    for _ in 0..512 {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf)?;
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
    file_len: u64,
    target_ts: &str,
) -> std::io::Result<Option<u64>> {
    let Some((first_off, first_ts)) = seek_next_timestamped_line(file, 0, file_len)? else {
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
        match seek_next_timestamped_line(file, mid, file_len)? {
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
    file.seek(SeekFrom::Start(lo))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut pos = lo;
    let mut buf = Vec::with_capacity(4096);
    if lo > 0 {
        let skipped = reader.read_until(b'\n', &mut buf)?;
        pos += skipped as u64;
    }
    while pos < best {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf)?;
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
        match binary_search_time_offset(&mut file, file_len, &start_ts).map_err(|source| {
            InspectError::Io {
                path: source_path.display().to_string(),
                source,
            }
        })? {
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
            raw.clear();
            let n = reader
                .read_until(b'\n', &mut raw)
                .map_err(|source| InspectError::Io {
                    path: source_path.display().to_string(),
                    source,
                })?;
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
            raw.clear();
            let n = reader
                .read_until(b'\n', &mut raw)
                .map_err(|source| InspectError::Io {
                    path: source_path.display().to_string(),
                    source,
                })?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn analyzes_multiline_stacktraces_and_minute_buckets() {
        let dir = tempdir().unwrap();
        let log = dir.path().join("app.log");
        fs::write(
            &log,
            "\
2026-12-26 02:10:01 INFO  [main] job started traceId=T-100
2026-12-26 02:10:05 ERROR [worker-1] failed order 9981 traceId=T-100
java.lang.NullPointerException: missing account 9981
    at com.otterflow.BatchStep.run(BatchStep.java:42)
2026-12-26 02:11:02 ERROR [worker-2] failed order 9982 traceId=T-200
java.lang.NullPointerException: missing account 9982
    at com.otterflow.BatchStep.run(BatchStep.java:42)
2026-12-26 02:11:10 WARN  [worker-2] retry scheduled traceId=T-200
",
        )
        .unwrap();

        let report =
            analyze_log_with_progress(&log, &LogAnalyzeOptions::default(), None, |_| {}).unwrap();
        assert_eq!(report.total_events, 4);
        assert_eq!(report.error_events, 2);
        assert_eq!(report.warn_events, 1);
        assert_eq!(report.multiline_events, 2);
        assert_eq!(report.minute_buckets.len(), 2);
        assert_eq!(report.top_errors.len(), 1);
        assert_eq!(report.top_errors[0].count, 2);
        assert!(report.top_errors[0]
            .sample_snippet
            .contains("BatchStep.java:42"));
    }

    #[test]
    fn slices_large_ordered_log_via_binary_search_and_extracts_trace() {
        let dir = tempdir().unwrap();
        let log = dir.path().join("big.log");
        let sliced = dir.path().join("slice.log");
        let traced = dir.path().join("trace.log");

        // 构造 > 200KB 有序日志以触发二分查找
        let mut content = String::new();
        for i in 0..3000 {
            let min = i / 60;
            let sec = i % 60;
            content.push_str(&format!(
                "2026-12-26 02:{:02}:{:02} INFO [w-1] traceId=TR-{:04} payload=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
                min, sec, i
            ));
            if i == 610 {
                content
                    .push_str("java.io.IOException: disk hiccup\n    at Line.one(Line.java:1)\n");
            }
        }
        fs::write(&log, &content).unwrap();

        let slice_rep = slice_log_by_time_with_progress(
            &log,
            &sliced,
            &LogTimeSliceOptions {
                start_time: "2026-12-26 02:10:00".to_string(),
                end_time: "2026-12-26 02:10:20".to_string(),
                force_linear: false,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert!(slice_rep.used_binary_search);
        assert!(slice_rep.matched_lines >= 21);
        let sliced_text = fs::read_to_string(&sliced).unwrap();
        assert!(sliced_text.contains("02:10:00"));
        assert!(sliced_text.contains("02:10:20"));
        assert!(!sliced_text.contains("02:09:59"));

        let trace_rep = extract_log_trace_with_progress(
            &log,
            &traced,
            &LogTraceExtractOptions {
                keywords: vec!["TR-0610".to_string()],
                ignore_case: false,
                levels: vec![],
                max_events: 0,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(trace_rep.matched_events, 1);
        assert_eq!(trace_rep.written_lines, 3); // 首行 + 2 行异常栈完整抽出
        assert!(fs::read_to_string(&traced).unwrap().contains("IOException"));
    }
}
