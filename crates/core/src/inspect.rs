use std::collections::VecDeque;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::bounded_read::{DEFAULT_MAX_LINE_BYTES, read_line_bounded};
use crate::progress::{ProgressEmitter, TaskProgress, is_cancelled};
use crate::sniff::LineEndingStyle;

const DEFAULT_MAX_ISSUES: usize = 50;
/// 稀疏行偏移索引步长：每 4,096 行记录 1 个字节偏移，千万行仅占约 20 KiB。
pub const SPARSE_INDEX_STRIDE: u64 = 4096;

#[derive(Debug, Error)]
pub enum InspectError {
    #[error("无法读取文件 {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("参数无效: {0}")]
    InvalidOption(String),
    #[error("任务已被用户取消")]
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInspectOptions {
    /// 可选分隔符（例如 `,`、`|`、`\t`），设置后会校验每行列数与首条数据行是否一致。
    pub delimiter: Option<char>,
    /// 是否启用 RFC 4180 引号感知切分（默认 true，避免带引号字段内的分隔符误报）。
    #[serde(default = "default_csv_quoted")]
    pub csv_quoted: bool,
    /// 可选定长行字节宽度（不含换行符），设置后会校验每行字节长度。
    pub fixed_byte_width: Option<usize>,
    /// 最多记录多少条异常行样例（默认 50，避免大文件返回体过大）。
    pub max_issues: Option<usize>,
    /// 跳过文件开头的表头行数（不参与列数/定长格式校验，仍计入总行数与 SHA-256）。
    #[serde(default)]
    pub skip_header_lines: u64,
    /// 跳过文件末尾的表尾控制行数（不参与列数/定长格式校验，仍计入总行数与 SHA-256）。
    #[serde(default)]
    pub skip_footer_lines: usize,
}

fn default_csv_quoted() -> bool {
    true
}

impl Default for FileInspectOptions {
    fn default() -> Self {
        Self {
            delimiter: None,
            csv_quoted: true,
            fixed_byte_width: None,
            max_issues: Some(DEFAULT_MAX_ISSUES),
            skip_header_lines: 0,
            skip_footer_lines: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LineIssue {
    pub line_number: u64,
    pub kind: String,
    pub detail: String,
}

/// 稀疏行偏移索引（借鉴 klogg），支持大文件按行号近 O(1) seek 跳转。
#[derive(Debug, Clone, Default)]
pub struct SparseLineIndex {
    pub stride: u64,
    /// `offsets[k]` 对应第 `k * stride + 1` 行（1-based）的起始字节偏移。
    pub offsets: Vec<u64>,
    pub total_lines: u64,
}

impl SparseLineIndex {
    pub fn new(stride: u64) -> Self {
        Self {
            stride: stride.max(1),
            offsets: Vec::new(),
            total_lines: 0,
        }
    }

    /// 查找距离目标行 `line_number`（1-based）最近的锚点 `(anchor_line, byte_offset)`。
    pub fn anchor_for_line(&self, line_number: u64) -> (u64, u64) {
        if self.offsets.is_empty() || line_number <= 1 {
            return (1, 0);
        }
        let bucket = ((line_number - 1) / self.stride) as usize;
        let clamped = bucket.min(self.offsets.len() - 1);
        let anchor_line = (clamped as u64) * self.stride + 1;
        (anchor_line, self.offsets[clamped])
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInspectReport {
    pub file_name: String,
    pub byte_size: u64,
    pub line_count: u64,
    pub blank_lines: u64,
    pub sha256: String,
    pub has_utf8_bom: bool,
    pub line_ending: LineEndingStyle,
    pub invalid_utf8_lines: u64,
    pub format_mismatch_lines: u64,
    pub expected_columns: Option<usize>,
    pub elapsed_ms: u64,
    pub throughput_mb_s: f64,
    pub issues: Vec<LineIssue>,
    pub healthy: bool,
}

/// 按 RFC 4180（可选引号感知）统计单行字段数；无引号行自动走高速字节扫描路径。
pub fn count_delimited_fields(text: &str, delimiter: char, csv_quoted: bool) -> usize {
    if !csv_quoted || !text.as_bytes().contains(&b'"') {
        if delimiter.is_ascii() {
            let delim_byte = delimiter as u8;
            return text.as_bytes().iter().filter(|&&b| b == delim_byte).count() + 1;
        }
        return text.split(delimiter).count();
    }
    let mut fields = 1usize;
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                // 双引号转义 `""`
                chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if ch == delimiter && !in_quotes {
            fields += 1;
        }
    }
    fields
}

/// 零堆分配流式遍历单行字段（无引号行 0 次 Vec/String 分配），供画像、对账、脱敏等热路径复用。
pub fn for_each_delimited_field<F>(text: &str, delimiter: char, csv_quoted: bool, mut on_field: F)
where
    F: FnMut(usize, &str),
{
    if !csv_quoted || !text.as_bytes().contains(&b'"') {
        for (idx, part) in text.split(delimiter).enumerate() {
            on_field(idx, part);
        }
        return;
    }
    let mut idx = 0usize;
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                current.push('"');
                chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if ch == delimiter && !in_quotes {
            on_field(idx, &current);
            current.clear();
            idx += 1;
        } else {
            current.push(ch);
        }
    }
    on_field(idx, &current);
}

/// 将单个字段按 RFC 4180 安全直写到输出缓冲，避免每行额外拼装中间 `String`。
pub fn write_delimited_field<W: std::io::Write>(
    writer: &mut W,
    field: &str,
    delimiter: char,
) -> std::io::Result<()> {
    let needs_quote = if delimiter.is_ascii() {
        let d = delimiter as u8;
        field
            .as_bytes()
            .iter()
            .any(|&b| b == d || b == b'"' || b == b'\n' || b == b'\r')
    } else {
        field.contains(delimiter)
            || field.contains('"')
            || field.contains('\n')
            || field.contains('\r')
    };
    if !needs_quote {
        return writer.write_all(field.as_bytes());
    }
    writer.write_all(b"\"")?;
    for ch in field.chars() {
        if ch == '"' {
            writer.write_all(b"\"\"")?;
        } else {
            let mut buf = [0u8; 4];
            writer.write_all(ch.encode_utf8(&mut buf).as_bytes())?;
        }
    }
    writer.write_all(b"\"")
}

/// 按 RFC 4180（可选引号感知）将单行拆分为字段列表，供检索、对账、脱敏与规则校验复用。
pub fn split_delimited_fields(text: &str, delimiter: char, csv_quoted: bool) -> Vec<String> {
    if !csv_quoted {
        return text.split(delimiter).map(ToOwned::to_owned).collect();
    }
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                current.push('"');
                chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if ch == delimiter && !in_quotes {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    fields.push(current);
    fields
}

/// 将字段列表按 RFC 4180 安全拼接为单行文本。
pub fn join_delimited_fields(fields: &[String], delimiter: char) -> String {
    let mut out = String::new();
    for (idx, field) in fields.iter().enumerate() {
        if idx > 0 {
            out.push(delimiter);
        }
        let needs_quote = field.contains(delimiter)
            || field.contains('"')
            || field.contains('\n')
            || field.contains('\r');
        if needs_quote {
            out.push('"');
            for ch in field.chars() {
                if ch == '"' {
                    out.push('"');
                }
                out.push(ch);
            }
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    out
}

/// 流式扫描任意大小的文件，常驻内存 O(单行大小)，输出 SHA-256、行数与编码/格式异常定位。
pub fn inspect_file(
    path: &Path,
    options: &FileInspectOptions,
) -> Result<FileInspectReport, InspectError> {
    let (report, _) = inspect_file_with_progress(path, options, None, |_| {})?;
    Ok(report)
}

/// 带实时进度回调、取消令牌与稀疏行偏移索引构建的流式预检入口。
pub fn inspect_file_with_progress<F>(
    path: &Path,
    options: &FileInspectOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<(FileInspectReport, SparseLineIndex), InspectError>
where
    F: FnMut(TaskProgress),
{
    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let total_bytes = file
        .metadata()
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();

    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = Vec::with_capacity(4096);
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);
    let mut sparse_index = SparseLineIndex::new(SPARSE_INDEX_STRIDE);

    let max_issues = options.max_issues.unwrap_or(DEFAULT_MAX_ISSUES);
    let mut byte_size: u64 = 0;
    let mut line_count: u64 = 0;
    let mut blank_lines: u64 = 0;
    let mut has_utf8_bom = false;
    let mut lf_lines: u64 = 0;
    let mut crlf_lines: u64 = 0;
    let mut state = ValidationState::new(options, max_issues);
    // 固定长度轻量摘要滑动窗口：仅保存每行 O(1) 校验摘要（零原始行字节缓存），彻底消除 skip_footer_lines 内存放大
    let mut footer_window: VecDeque<PendingLineSummary> =
        VecDeque::with_capacity(options.skip_footer_lines.min(1024).saturating_add(1));

    loop {
        if line_count.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }

        let line_start_offset = byte_size;
        let n = read_line_bounded(&mut reader, &mut buf, DEFAULT_MAX_LINE_BYTES, path, cancel)?;
        if n == 0 {
            break;
        }

        if line_count.is_multiple_of(SPARSE_INDEX_STRIDE) {
            sparse_index.offsets.push(line_start_offset);
        }

        byte_size += n as u64;
        line_count += 1;
        hasher.update(&buf);

        if buf.ends_with(b"\r\n") {
            crlf_lines += 1;
        } else if buf.ends_with(b"\n") {
            lf_lines += 1;
        }

        let mut content_bytes = trim_line_ending(&buf);
        if line_count == 1 && content_bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            has_utf8_bom = true;
            content_bytes = &content_bytes[3..];
        }

        if content_bytes.is_empty() {
            blank_lines += 1;
        }

        if line_count > options.skip_header_lines {
            let summary = PendingLineSummary::evaluate(line_count, content_bytes, options);
            if options.skip_footer_lines == 0 {
                state.validate_summary(summary);
            } else {
                footer_window.push_back(summary);
                if footer_window.len() > options.skip_footer_lines
                    && let Some(ready) = footer_window.pop_front()
                {
                    state.validate_summary(ready);
                }
            }
        }

        emitter.maybe_emit(byte_size, line_count);
    }

    if is_cancelled(cancel) {
        return Err(InspectError::Cancelled);
    }

    sparse_index.total_lines = line_count;
    emitter.finish(byte_size, line_count);
    let (elapsed_ms, throughput_mb_s) = emitter.elapsed_and_throughput(byte_size);

    let line_ending = match (lf_lines > 0, crlf_lines > 0) {
        (true, true) => LineEndingStyle::Mixed,
        (true, false) => LineEndingStyle::Lf,
        (false, true) => LineEndingStyle::Crlf,
        (false, false) => LineEndingStyle::None,
    };

    let digest = hasher.finalize();
    let sha256 = format!("{:x}", digest);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let report = FileInspectReport {
        file_name,
        byte_size,
        line_count,
        blank_lines,
        sha256,
        has_utf8_bom,
        line_ending,
        invalid_utf8_lines: state.invalid_utf8_lines,
        format_mismatch_lines: state.format_mismatch_lines,
        expected_columns: state.expected_columns,
        elapsed_ms,
        throughput_mb_s,
        healthy: state.invalid_utf8_lines == 0 && state.format_mismatch_lines == 0,
        issues: state.issues,
    };

    Ok((report, sparse_index))
}

/// 单行 O(1) 轻量预检摘要：仅占用常数栈空间，绝不缓存原始行字节，避免 `skip_footer_lines` 导致 RSS 放大。
#[derive(Debug, Clone, Copy)]
struct PendingLineSummary {
    line_number: u64,
    byte_len: usize,
    invalid_utf8_offset: Option<usize>,
    delimited_cols: Option<usize>,
}

impl PendingLineSummary {
    fn evaluate(line_number: u64, content_bytes: &[u8], options: &FileInspectOptions) -> Self {
        match std::str::from_utf8(content_bytes) {
            Ok(text) => {
                let delimited_cols = options
                    .delimiter
                    .map(|delim| count_delimited_fields(text, delim, options.csv_quoted));
                Self {
                    line_number,
                    byte_len: content_bytes.len(),
                    invalid_utf8_offset: None,
                    delimited_cols,
                }
            }
            Err(err) => Self {
                line_number,
                byte_len: content_bytes.len(),
                invalid_utf8_offset: Some(err.valid_up_to()),
                delimited_cols: None,
            },
        }
    }
}

struct ValidationState<'a> {
    options: &'a FileInspectOptions,
    max_issues: usize,
    invalid_utf8_lines: u64,
    format_mismatch_lines: u64,
    expected_columns: Option<usize>,
    issues: Vec<LineIssue>,
}

impl<'a> ValidationState<'a> {
    fn new(options: &'a FileInspectOptions, max_issues: usize) -> Self {
        Self {
            options,
            max_issues,
            invalid_utf8_lines: 0,
            format_mismatch_lines: 0,
            expected_columns: None,
            issues: Vec::new(),
        }
    }

    fn validate_summary(&mut self, summary: PendingLineSummary) {
        if let Some(expected_width) = self.options.fixed_byte_width
            && summary.byte_len != expected_width
        {
            self.format_mismatch_lines += 1;
            if self.issues.len() < self.max_issues {
                self.issues.push(LineIssue {
                    line_number: summary.line_number,
                    kind: "FIXED_WIDTH_MISMATCH".to_string(),
                    detail: format!(
                        "期望 {} 字节，实际 {} 字节",
                        expected_width, summary.byte_len
                    ),
                });
            }
        }

        if let Some(offset) = summary.invalid_utf8_offset {
            self.invalid_utf8_lines += 1;
            if self.issues.len() < self.max_issues {
                self.issues.push(LineIssue {
                    line_number: summary.line_number,
                    kind: "INVALID_UTF8".to_string(),
                    detail: format!("偏移 {} 处包含非法 UTF-8 字节", offset),
                });
            }
        } else if let Some(cols) = summary.delimited_cols {
            let expected = *self.expected_columns.get_or_insert(cols);
            if cols != expected {
                self.format_mismatch_lines += 1;
                if self.issues.len() < self.max_issues {
                    self.issues.push(LineIssue {
                        line_number: summary.line_number,
                        kind: "COLUMN_COUNT_MISMATCH".to_string(),
                        detail: format!("期望 {} 列，实际 {} 列", expected, cols),
                    });
                }
            }
        }
    }
}

fn trim_line_ending(bytes: &[u8]) -> &[u8] {
    let without_lf = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    without_lf.strip_suffix(b"\r").unwrap_or(without_lf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::new_cancel_token;
    use std::io::Write;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use tempfile::NamedTempFile;

    #[test]
    fn inspects_csv_and_detects_bad_columns_and_utf8() {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(b"id,name,amount\n1,alice,100\n2,bob\n")
            .unwrap();
        tmp.write_all(&[b'3', b',', 0xff, 0xfe, b',', b'5', b'\n'])
            .unwrap();
        tmp.flush().unwrap();

        let report = inspect_file(
            tmp.path(),
            &FileInspectOptions {
                delimiter: Some(','),
                csv_quoted: true,
                fixed_byte_width: None,
                max_issues: Some(10),
                skip_header_lines: 0,
                skip_footer_lines: 0,
            },
        )
        .unwrap();

        assert_eq!(report.line_count, 4);
        assert_eq!(report.expected_columns, Some(3));
        assert_eq!(report.format_mismatch_lines, 1);
        assert_eq!(report.invalid_utf8_lines, 1);
        assert!(!report.healthy);
        assert_eq!(report.issues.len(), 2);
        assert_eq!(report.issues[0].line_number, 3);
        assert_eq!(report.issues[1].line_number, 4);
    }

    #[test]
    fn handles_rfc4180_quoted_delimiters_and_bom_and_skip_header_footer() {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(&[0xEF, 0xBB, 0xBF]).unwrap();
        tmp.write_all(b"HEADER_ONLY_ONE_COL\r\n").unwrap();
        tmp.write_all(b"1,\"alice, jr\",100\r\n").unwrap();
        tmp.write_all(b"2,\"bob \"\"the\"\" cat\",200\n").unwrap();
        tmp.write_all(b"TRAILER|TOTAL=2\n").unwrap();
        tmp.flush().unwrap();

        let opts = FileInspectOptions {
            delimiter: Some(','),
            csv_quoted: true,
            fixed_byte_width: None,
            max_issues: Some(10),
            skip_header_lines: 1,
            skip_footer_lines: 1,
        };
        let (report, index) = inspect_file_with_progress(tmp.path(), &opts, None, |_| {}).unwrap();
        assert!(report.healthy);
        assert!(report.has_utf8_bom);
        assert_eq!(report.line_ending, LineEndingStyle::Mixed);
        assert_eq!(report.line_count, 4);
        assert_eq!(report.expected_columns, Some(3));
        assert_eq!(index.total_lines, 4);
        assert_eq!(index.anchor_for_line(3), (1, 0));
    }

    #[test]
    fn cancels_streaming_inspect_cleanly() {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(b"a,b\n1,2\n").unwrap();
        tmp.flush().unwrap();

        let token = new_cancel_token();
        token.store(true, Ordering::Relaxed);
        let err = inspect_file_with_progress(
            tmp.path(),
            &FileInspectOptions::default(),
            Some(&token),
            |_| {},
        )
        .unwrap_err();
        assert!(matches!(err, InspectError::Cancelled));
    }

    #[test]
    fn cancels_streaming_inspect_mid_scan_after_progress_and_completes_normally_without_cancel() {
        // 构造 ~9 MiB 合成大文件（超过 4 MiB 进度步长），用于对比“扫描中取消”与“正常完成对照”
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(b"id,payload,amount\n").unwrap();
        let pad = "x".repeat(900);
        let total_data_rows = 10_000u64;
        for i in 1..=total_data_rows {
            writeln!(tmp, "{i},{pad},100").unwrap();
        }
        tmp.flush().unwrap();
        let total_bytes = tmp.as_file().metadata().unwrap().len();
        assert!(total_bytes > 8 * 1024 * 1024);

        let token = new_cancel_token();
        let token_for_cb = Arc::clone(&token);
        let mut cancelled_progress = Vec::new();
        let err = inspect_file_with_progress(
            tmp.path(),
            &FileInspectOptions::default(),
            Some(&token),
            |progress| {
                cancelled_progress.push(progress);
                token_for_cb.store(true, Ordering::Relaxed);
            },
        )
        .unwrap_err();
        assert!(matches!(err, InspectError::Cancelled));
        assert!(
            !cancelled_progress.is_empty(),
            "扫描中取消前应至少触发一次中间进度回调"
        );
        assert!(cancelled_progress.iter().all(|p| !p.done));
        assert!(
            cancelled_progress[0].bytes_processed < total_bytes,
            "取消应在扫描完整个文件前中止"
        );

        // 正常完成对照：同一文件未取消时完整扫完并上报 done=true
        let mut completed_progress = Vec::new();
        let (report, _) = inspect_file_with_progress(
            tmp.path(),
            &FileInspectOptions::default(),
            None,
            |progress| completed_progress.push(progress),
        )
        .unwrap();
        assert!(report.healthy);
        assert_eq!(report.line_count, total_data_rows + 1);
        assert_eq!(report.byte_size, total_bytes);
        assert!(completed_progress.last().is_some_and(|p| p.done));
    }

    #[test]
    fn skip_footer_lines_validates_wide_lines_in_constant_memory_without_buffering_raw_bytes() {
        let mut tmp = NamedTempFile::new().unwrap();
        // 65 行每行 ~1 MiB（第 1 行 3 列，后 64 行作为表尾仅 1 列，应全部被跳过且不缓存 64 MiB 原始字节）
        let pad = "x".repeat(1024 * 1024);
        writeln!(tmp, "a,b,{pad}").unwrap();
        for _ in 0..64 {
            writeln!(tmp, "FOOTER_{pad}").unwrap();
        }
        tmp.flush().unwrap();

        let report = inspect_file(
            tmp.path(),
            &FileInspectOptions {
                delimiter: Some(','),
                csv_quoted: true,
                fixed_byte_width: None,
                max_issues: Some(10),
                skip_header_lines: 0,
                skip_footer_lines: 64,
            },
        )
        .unwrap();
        assert!(report.healthy);
        assert_eq!(report.line_count, 65);
        assert_eq!(report.expected_columns, Some(3));
        assert_eq!(report.format_mismatch_lines, 0);

        // 若所有非表头行都被 skip_footer_lines 跳过，expected_columns 保持 None
        let all_skipped = inspect_file(
            tmp.path(),
            &FileInspectOptions {
                delimiter: Some(','),
                csv_quoted: true,
                fixed_byte_width: None,
                max_issues: Some(10),
                skip_header_lines: 1,
                skip_footer_lines: 64,
            },
        )
        .unwrap();
        assert!(all_skipped.healthy);
        assert_eq!(all_skipped.expected_columns, None);
    }
}
