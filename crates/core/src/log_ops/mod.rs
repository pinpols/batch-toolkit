//! 运维大日志流式分析与毫秒级二分切片引擎（O(单条日志事件) 常驻内存）。

use serde::{Deserialize, Serialize};

mod analyze;
mod slice_trace;

pub use analyze::analyze_log_with_progress;
pub use slice_trace::{extract_log_trace_with_progress, slice_log_by_time_with_progress};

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

/// 归一化异常消息/堆栈首行，先擦除凭据/密钥再去除数字，生成稳定且不泄露凭据的指纹。
fn build_error_fingerprint(first_line: &str, exception_line: Option<&str>) -> String {
    let raw = exception_line.unwrap_or(first_line);
    // 先擦除 Bearer / JWT / API Key / token= / password= 等凭据，防止数字归一化破坏密钥匹配导致半截泄露
    let (redacted_raw, _) = crate::ai_context::redact_secrets(raw);
    // 去掉行首时间戳与常见方括号线程信息
    let trimmed = if redacted_raw.len() > 24 && extract_line_timestamp(&redacted_raw).is_some() {
        redacted_raw[19..].trim_start()
    } else {
        redacted_raw.trim()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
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
        assert!(
            report.top_errors[0]
                .sample_snippet
                .contains("BatchStep.java:42")
        );
    }

    #[test]
    fn error_fingerprint_redacts_secrets_before_digit_normalization() {
        let dir = tempdir().unwrap();
        let log = dir.path().join("auth.log");
        fs::write(
            &log,
            "2026-12-29 10:00:01 ERROR [main] AuthException: Bearer ab1SecretTokenXYZ key=sk-a1bcdefghij token=URL_TOK_99\n",
        )
        .unwrap();

        let report =
            analyze_log_with_progress(&log, &LogAnalyzeOptions::default(), None, |_| {}).unwrap();
        assert_eq!(report.top_errors.len(), 1);
        let fp = &report.top_errors[0].fingerprint;
        assert!(!fp.contains("SecretTokenXYZ"), "fingerprint leaked: {fp}");
        assert!(!fp.contains("bcdefghij"), "fingerprint leaked: {fp}");
        assert!(!fp.contains("URL_TOK"), "fingerprint leaked: {fp}");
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
