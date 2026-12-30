use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use encoding_rs::{Encoding, GB18030, GBK, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use serde::{Deserialize, Serialize};

use crate::ai_context::truncate_utf8_bytes;
use crate::bounded_read::{DEFAULT_MAX_LINE_BYTES, read_line_bounded, skip_line_bounded};
use crate::encoding::detect_encoding;
use crate::inspect::{InspectError, SparseLineIndex};
use crate::path_guard::reject_special_input_path;
use crate::progress::is_cancelled;
use crate::tool_registry::ReadBudget;

const TAIL_CHUNK_SIZE: u64 = 64 * 1024;
const BUDGETED_TAIL_CHUNK_SIZE: u64 = 16 * 1024;
/// 反向尾部采样最大读取字节预算（16 MiB），防止无换行符超大文件无限向前回溯撑爆内存。
const MAX_TAIL_SCAN_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePreview {
    pub file_name: String,
    pub start_line: u64,
    pub lines: Vec<String>,
    pub has_more: bool,
}

/// 受行数、总字节、单行字节与超时四维预算约束的流式预览结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetedPreview {
    pub file_name: String,
    pub detected_encoding: String,
    /// 起始行号（1-based）；当尾部预览从大文件中间偏移开始扫描无法确定绝对行号时为 `None`。
    pub start_line: Option<u64>,
    pub lines: Vec<String>,
    pub has_more: bool,
    pub truncated: bool,
    pub truncated_lines: usize,
    pub returned_bytes: usize,
    pub returned_lines: usize,
    pub truncation_reason: Option<String>,
}

/// 按起始行与条数流式预览大文件片段，不把整文件加载进内存。
pub fn preview_lines(
    path: &Path,
    start_line: u64,
    limit: usize,
) -> Result<FilePreview, InspectError> {
    preview_lines_with_index(path, start_line, limit, None)
}

/// 借助稀疏行偏移索引（如有）近 O(1) 跳转并流式预览大文件片段。
pub fn preview_lines_with_index(
    path: &Path,
    start_line: u64,
    limit: usize,
    index: Option<&SparseLineIndex>,
) -> Result<FilePreview, InspectError> {
    let mut file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let start = start_line.max(1);
    let capped_limit = limit.clamp(1, 500);

    let (anchor_line, byte_offset) = index
        .map(|idx| idx.anchor_for_line(start))
        .unwrap_or((1, 0));
    if byte_offset > 0 {
        file.seek(SeekFrom::Start(byte_offset))
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
    }

    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut buf = Vec::with_capacity(4096);
    let mut current: u64 = anchor_line.saturating_sub(1);
    let mut lines = Vec::with_capacity(capped_limit);
    let mut has_more = false;

    loop {
        if current + 1 < start {
            // 零堆分配有界跳过前置行，即使遇到超长行也绝不撑爆 RSS
            let skipped = skip_line_bounded(&mut reader, DEFAULT_MAX_LINE_BYTES, path, None)?;
            if skipped == 0 {
                break;
            }
            current += 1;
            continue;
        }
        let n = read_line_bounded(&mut reader, &mut buf, DEFAULT_MAX_LINE_BYTES, path, None)?;
        if n == 0 {
            break;
        }
        current += 1;
        if lines.len() >= capped_limit {
            has_more = true;
            break;
        }
        let mut trimmed = trim_crlf(&buf);
        if current == 1 && trimmed.starts_with(&[0xEF, 0xBB, 0xBF]) {
            trimmed = &trimmed[3..];
        }
        lines.push(String::from_utf8_lossy(trimmed).into_owned());
    }

    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    Ok(FilePreview {
        file_name,
        start_line: start,
        lines,
        has_more,
    })
}

/// 从文件末尾反向按块读取最后 `limit` 行，适合 10GB+ 文件秒级核验汇总尾行（Tail）。
pub fn preview_tail(
    path: &Path,
    limit: usize,
    known_total_lines: Option<u64>,
) -> Result<FilePreview, InspectError> {
    let mut file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let file_size = file
        .metadata()
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();
    let capped_limit = limit.clamp(1, 500);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    if file_size == 0 {
        return Ok(FilePreview {
            file_name,
            start_line: 1,
            lines: Vec::new(),
            has_more: false,
        });
    }

    // 反向按 64 KiB 分块读取，直到收集够 capped_limit + 1 个换行符、抵达文件头或触及 16 MiB 安全预算
    let mut pos = file_size;
    let mut scanned_bytes: u64 = 0;
    let mut collected_chunks: Vec<Vec<u8>> = Vec::new();
    let mut newline_count = 0usize;
    let target_newlines = capped_limit + 1;

    while pos > 0 && newline_count <= target_newlines && scanned_bytes < MAX_TAIL_SCAN_BYTES {
        let chunk_len = TAIL_CHUNK_SIZE
            .min(pos)
            .min(MAX_TAIL_SCAN_BYTES - scanned_bytes);
        pos -= chunk_len;
        scanned_bytes += chunk_len;
        file.seek(SeekFrom::Start(pos))
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
        let mut chunk = vec![0u8; chunk_len as usize];
        file.read_exact(&mut chunk)
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
        newline_count += chunk.iter().filter(|&&b| b == b'\n').count();
        collected_chunks.push(chunk);
    }

    collected_chunks.reverse();
    let total_len: usize = collected_chunks.iter().map(Vec::len).sum();
    let mut tail_bytes = Vec::with_capacity(total_len);
    for chunk in collected_chunks {
        tail_bytes.extend_from_slice(&chunk);
    }

    let trimmed_all = tail_bytes.strip_suffix(b"\n").unwrap_or(&tail_bytes);
    let mut raw_lines: Vec<&[u8]> = trimmed_all.split(|&b| b == b'\n').collect();
    if raw_lines.len() > capped_limit {
        raw_lines = raw_lines.split_off(raw_lines.len() - capped_limit);
    }

    let lines: Vec<String> = raw_lines
        .into_iter()
        .enumerate()
        .map(|(i, line)| {
            let mut clean = line.strip_suffix(b"\r").unwrap_or(line);
            if pos == 0 && i == 0 && clean.starts_with(&[0xEF, 0xBB, 0xBF]) {
                clean = &clean[3..];
            }
            String::from_utf8_lossy(clean).into_owned()
        })
        .collect();

    let start_line = match known_total_lines {
        Some(total) if total >= lines.len() as u64 => total - (lines.len() as u64) + 1,
        _ => 1,
    };

    Ok(FilePreview {
        file_name,
        start_line,
        lines,
        has_more: false,
    })
}

fn trim_crlf(buf: &[u8]) -> &[u8] {
    let without_lf = buf.strip_suffix(b"\n").unwrap_or(buf);
    without_lf.strip_suffix(b"\r").unwrap_or(without_lf)
}

/// 流式按预算预览文件指定起始行片段：
/// 1. 打开前先执行 `reject_special_input_path`；
/// 2. 自动识别 UTF-8 / GB18030 / GBK / UTF-16LE / UTF-16BE / WINDOWS-1252；
/// 3. 在读取期间实时执行 `max_line_bytes`、`max_bytes`、`max_lines`、`max_duration_ms`，
///    超长行超出 `max_line_bytes` 的剩余字节直接流式跳过不入堆，彻底杜绝 OOM。
pub fn preview_lines_budgeted(
    path: &Path,
    start_line: u64,
    budget: &ReadBudget,
    cancel: Option<&AtomicBool>,
) -> Result<BudgetedPreview, InspectError> {
    reject_special_input_path(path)?;
    if is_cancelled(cancel) {
        return Err(InspectError::Cancelled);
    }

    let started = Instant::now();
    let deadline = started
        .checked_add(Duration::from_millis(
            budget.max_duration_ms.clamp(100, 60_000),
        ))
        .unwrap_or(started);
    let detected = detect_encoding(path)?;
    let enc = resolve_encoding_by_name(&detected.detected);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let start = start_line.max(1);

    if enc == UTF_16LE || enc == UTF_16BE {
        return preview_lines_utf16_budgeted(
            path,
            &file_name,
            &detected.detected,
            enc,
            start,
            budget,
            cancel,
            deadline,
        );
    }

    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);

    let max_lines = budget.max_lines.max(1);
    let max_bytes = budget.max_bytes.max(64);
    let max_line_bytes = budget.max_line_bytes.max(64);
    let mut raw_buf = Vec::with_capacity(max_line_bytes.min(4096));

    let mut current: u64 = 0;
    let mut lines = Vec::with_capacity(max_lines.min(128));
    let mut returned_bytes = 0usize;
    let mut truncated = false;
    let mut truncated_lines = 0usize;
    let mut has_more = false;
    let mut truncation_reason: Option<String> = None;

    while current + 1 < start {
        match drain_line_until_nl(&mut reader, path, cancel, deadline)? {
            DrainOutcome::LineSkipped => current += 1,
            DrainOutcome::Eof => break,
            DrainOutcome::TimedOut => {
                truncated = true;
                has_more = true;
                truncation_reason = Some("MAX_DURATION_REACHED".to_string());
                break;
            }
        }
    }

    if truncation_reason.is_none() {
        while lines.len() < max_lines {
            if is_cancelled(cancel) {
                return Err(InspectError::Cancelled);
            }
            if Instant::now() >= deadline {
                truncated = true;
                has_more = true;
                truncation_reason = Some("MAX_DURATION_REACHED".to_string());
                break;
            }

            let read_res = read_line_capped(
                &mut reader,
                &mut raw_buf,
                max_line_bytes,
                path,
                cancel,
                deadline,
            )?;
            match read_res {
                CappedReadOutcome::Eof => break,
                CappedReadOutcome::TimedOut => {
                    truncated = true;
                    has_more = true;
                    truncation_reason = Some("MAX_DURATION_REACHED".to_string());
                    break;
                }
                CappedReadOutcome::Line {
                    was_truncated: line_cut,
                } => {
                    current += 1;
                    let mut slice = trim_crlf(&raw_buf);
                    if current == 1 && enc == UTF_8 && slice.starts_with(&[0xEF, 0xBB, 0xBF]) {
                        slice = &slice[3..];
                    }
                    let decoded_full = decode_line_bytes(slice, enc, line_cut);
                    let mut line_was_cut = line_cut;
                    let decoded = if decoded_full.len() > max_line_bytes {
                        line_was_cut = true;
                        truncate_utf8_bytes(&decoded_full, max_line_bytes).to_string()
                    } else {
                        decoded_full
                    };

                    if line_was_cut {
                        truncated = true;
                        truncated_lines += 1;
                        if truncation_reason.is_none() {
                            truncation_reason = Some("MAX_LINE_BYTES_REACHED".to_string());
                        }
                    }

                    if returned_bytes + decoded.len() > max_bytes {
                        if lines.is_empty() {
                            let clipped = truncate_utf8_bytes(&decoded, max_bytes).to_string();
                            returned_bytes += clipped.len();
                            lines.push(clipped);
                            if !line_was_cut {
                                truncated_lines += 1;
                            }
                        }
                        truncated = true;
                        has_more = true;
                        truncation_reason = Some("MAX_BYTES_REACHED".to_string());
                        break;
                    }

                    returned_bytes += decoded.len();
                    lines.push(decoded);
                }
            }
        }

        if !has_more && lines.len() >= max_lines {
            let peek = reader.fill_buf().map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
            if !peek.is_empty() {
                has_more = true;
                truncated = true;
                if truncation_reason.is_none() {
                    truncation_reason = Some("MAX_LINES_REACHED".to_string());
                }
            }
        }
    }

    let returned_lines = lines.len();
    Ok(BudgetedPreview {
        file_name,
        detected_encoding: detected.detected,
        start_line: Some(start),
        lines,
        has_more,
        truncated,
        truncated_lines,
        returned_bytes,
        returned_lines,
        truncation_reason,
    })
}

/// 受预算约束的流式尾部预览：反向小块读取并严格限制内存、单行长度、总字节与超时。
pub fn preview_tail_budgeted(
    path: &Path,
    budget: &ReadBudget,
    cancel: Option<&AtomicBool>,
) -> Result<BudgetedPreview, InspectError> {
    reject_special_input_path(path)?;
    if is_cancelled(cancel) {
        return Err(InspectError::Cancelled);
    }

    let started = Instant::now();
    let deadline = started
        .checked_add(Duration::from_millis(
            budget.max_duration_ms.clamp(100, 60_000),
        ))
        .unwrap_or(started);
    let detected = detect_encoding(path)?;
    let enc = resolve_encoding_by_name(&detected.detected);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let file_size = file
        .metadata()
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();

    if file_size == 0 {
        return Ok(BudgetedPreview {
            file_name,
            detected_encoding: detected.detected,
            start_line: Some(1),
            lines: Vec::new(),
            has_more: false,
            truncated: false,
            truncated_lines: 0,
            returned_bytes: 0,
            returned_lines: 0,
            truncation_reason: None,
        });
    }

    let max_lines = budget.max_lines.max(1);
    let max_bytes = budget.max_bytes.max(64);
    let max_line_bytes = budget.max_line_bytes.max(64);
    let tail_scan_cap = (max_bytes.saturating_mul(4) as u64).clamp(64 * 1024, 2 * 1024 * 1024);

    let mut pos = file_size;
    let mut scanned_bytes: u64 = 0;
    let mut collected_chunks: Vec<Vec<u8>> = Vec::new();
    let mut newline_count = 0usize;
    let target_newlines = max_lines + 1;
    let mut timed_out = false;
    let is_utf16 = enc == UTF_16LE || enc == UTF_16BE;

    while pos > 0 && newline_count <= target_newlines && scanned_bytes < tail_scan_cap {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        if Instant::now() >= deadline {
            timed_out = true;
            break;
        }
        let mut chunk_len = BUDGETED_TAIL_CHUNK_SIZE
            .min(pos)
            .min(tail_scan_cap - scanned_bytes);
        if is_utf16 && pos > chunk_len && (pos - chunk_len) % 2 == 1 {
            chunk_len = chunk_len.saturating_sub(1);
            if chunk_len == 0 {
                break;
            }
        }
        pos -= chunk_len;
        scanned_bytes += chunk_len;
        file.seek(SeekFrom::Start(pos))
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
        let mut chunk = vec![0u8; chunk_len as usize];
        file.read_exact(&mut chunk)
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
        newline_count += count_newlines_in_chunk(&chunk, enc);
        collected_chunks.push(chunk);
    }

    collected_chunks.reverse();
    let total_len: usize = collected_chunks.iter().map(Vec::len).sum();
    let mut tail_bytes = Vec::with_capacity(total_len);
    for chunk in collected_chunks {
        tail_bytes.extend_from_slice(&chunk);
    }

    let decoded_tail = decode_tail_buffer(&tail_bytes, enc, pos == 0);
    let trimmed_tail = decoded_tail.strip_suffix('\n').unwrap_or(&decoded_tail);
    let mut raw_lines: Vec<&str> = trimmed_tail
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    let mut truncated = timed_out;
    let mut truncation_reason = if timed_out {
        Some("MAX_DURATION_REACHED".to_string())
    } else {
        None
    };

    // 若不是从文件头开始读，首条切分片段可能不完整，若有更完整后续行则丢弃不完整前缀
    let mut dropped_leading = false;
    if pos > 0 && raw_lines.len() > 1 {
        raw_lines.remove(0);
        dropped_leading = true;
    }

    let raw_count_after_leading = raw_lines.len();
    let has_more = pos > 0 || raw_lines.len() > max_lines;
    if raw_lines.len() > max_lines {
        raw_lines = raw_lines.split_off(raw_lines.len() - max_lines);
        truncated = true;
        if truncation_reason.is_none() {
            truncation_reason = Some("MAX_LINES_REACHED".to_string());
        }
    }
    let dropped_by_lines = raw_count_after_leading.saturating_sub(raw_lines.len());

    let mut truncated_lines = 0usize;
    let mut selected_rev: Vec<String> = Vec::with_capacity(raw_lines.len());
    let mut returned_bytes = 0usize;
    let selected_candidates = raw_lines.len();

    // 从文件末尾向前选取行，确保优先保留最新尾行且不超 max_bytes
    for line in raw_lines.into_iter().rev() {
        let mut line_cut = false;
        let clipped = if line.len() > max_line_bytes {
            line_cut = true;
            truncate_utf8_bytes(line, max_line_bytes)
        } else {
            line
        };

        if returned_bytes + clipped.len() > max_bytes {
            if selected_rev.is_empty() {
                let first_clip = truncate_utf8_bytes(clipped, max_bytes);
                returned_bytes += first_clip.len();
                selected_rev.push(first_clip.to_string());
                truncated_lines += 1;
            }
            truncated = true;
            truncation_reason = Some("MAX_BYTES_REACHED".to_string());
            break;
        }

        if line_cut {
            truncated = true;
            truncated_lines += 1;
            if truncation_reason.is_none() {
                truncation_reason = Some("MAX_LINE_BYTES_REACHED".to_string());
            }
        }
        returned_bytes += clipped.len();
        selected_rev.push(clipped.to_string());
    }

    let dropped_by_bytes = selected_candidates.saturating_sub(selected_rev.len());
    if dropped_leading && !truncated && pos > 0 && selected_rev.len() == max_lines {
        truncated = true;
        if truncation_reason.is_none() {
            truncation_reason = Some("MAX_LINES_REACHED".to_string());
        }
    }

    selected_rev.reverse();
    let returned_lines = selected_rev.len();
    let start_line = if pos == 0 {
        Some(1 + (dropped_by_lines + dropped_by_bytes) as u64)
    } else {
        None
    };

    Ok(BudgetedPreview {
        file_name,
        detected_encoding: detected.detected,
        start_line,
        lines: selected_rev,
        has_more,
        truncated,
        truncated_lines,
        returned_bytes,
        returned_lines,
        truncation_reason,
    })
}

enum DrainOutcome {
    LineSkipped,
    Eof,
    TimedOut,
}

fn drain_line_until_nl<R: BufRead>(
    reader: &mut R,
    source_path: &Path,
    cancel: Option<&AtomicBool>,
    deadline: Instant,
) -> Result<DrainOutcome, InspectError> {
    let mut consumed_any = false;
    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Ok(DrainOutcome::TimedOut);
        }
        let available = reader.fill_buf().map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
        if available.is_empty() {
            return Ok(if consumed_any {
                DrainOutcome::LineSkipped
            } else {
                DrainOutcome::Eof
            });
        }
        consumed_any = true;
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            reader.consume(pos + 1);
            return Ok(DrainOutcome::LineSkipped);
        }
        let len = available.len();
        reader.consume(len);
    }
}

enum CappedReadOutcome {
    Eof,
    TimedOut,
    Line { was_truncated: bool },
}

/// 流式读取单行，最多仅向 `buf` 写入 `max_line_bytes` 字节；超出部分直接流式丢弃直到 `\n` 或 EOF。
fn read_line_capped<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_line_bytes: usize,
    source_path: &Path,
    cancel: Option<&AtomicBool>,
    deadline: Instant,
) -> Result<CappedReadOutcome, InspectError> {
    buf.clear();
    let mut saw_any = false;
    let mut was_truncated = false;

    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Ok(CappedReadOutcome::TimedOut);
        }
        let available = reader.fill_buf().map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
        if available.is_empty() {
            return Ok(if saw_any {
                CappedReadOutcome::Line { was_truncated }
            } else {
                CappedReadOutcome::Eof
            });
        }
        saw_any = true;

        let (take, found_nl) = match available.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (available.len(), false),
        };

        let content_end = if found_nl { take - 1 } else { take };
        let content_slice = &available[..content_end];
        if buf.len() < max_line_bytes {
            let room = max_line_bytes - buf.len();
            if content_slice.len() <= room {
                buf.extend_from_slice(content_slice);
            } else {
                buf.extend_from_slice(&content_slice[..room]);
                was_truncated = true;
            }
        } else if !(content_slice.is_empty() || (content_slice == b"\r" && found_nl)) {
            was_truncated = true;
        }

        reader.consume(take);
        if found_nl {
            return Ok(CappedReadOutcome::Line { was_truncated });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn preview_lines_utf16_budgeted(
    path: &Path,
    file_name: &str,
    detected_name: &str,
    enc: &'static Encoding,
    start_line: u64,
    budget: &ReadBudget,
    cancel: Option<&AtomicBool>,
    deadline: Instant,
) -> Result<BudgetedPreview, InspectError> {
    let mut file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut decoder = enc.new_decoder();
    let max_lines = budget.max_lines.max(1);
    let max_bytes = budget.max_bytes.max(64);
    let max_line_bytes = budget.max_line_bytes.max(64);

    let mut in_buf = vec![0u8; 16 * 1024];
    let mut decoded_chunk = String::with_capacity(32 * 1024);
    let mut current_line = String::with_capacity(max_line_bytes.min(4096));
    let mut current_line_cut = false;
    let mut line_no: u64 = 1;
    let mut lines: Vec<String> = Vec::new();
    let mut returned_bytes = 0usize;
    let mut truncated = false;
    let mut truncated_lines = 0usize;
    let mut has_more = false;
    let mut truncation_reason: Option<String> = None;

    'outer: loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        if Instant::now() >= deadline {
            truncated = true;
            has_more = true;
            truncation_reason = Some("MAX_DURATION_REACHED".to_string());
            break;
        }

        let n = file.read(&mut in_buf).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let last = n == 0;
        let mut offset = 0usize;

        loop {
            decoded_chunk.clear();
            let (res, read_bytes, _) =
                decoder.decode_to_string(&in_buf[offset..n], &mut decoded_chunk, last);
            offset += read_bytes;

            for ch in decoded_chunk.chars() {
                if ch == '\n' {
                    if line_no >= start_line {
                        if lines.len() >= max_lines {
                            has_more = true;
                            truncated = true;
                            if truncation_reason.is_none() {
                                truncation_reason = Some("MAX_LINES_REACHED".to_string());
                            }
                            break 'outer;
                        }
                        if current_line.ends_with('\r') {
                            current_line.pop();
                        }
                        if current_line_cut {
                            truncated = true;
                            truncated_lines += 1;
                            if truncation_reason.is_none() {
                                truncation_reason = Some("MAX_LINE_BYTES_REACHED".to_string());
                            }
                        }
                        if returned_bytes + current_line.len() > max_bytes {
                            if lines.is_empty() {
                                let clip =
                                    truncate_utf8_bytes(&current_line, max_bytes).to_string();
                                returned_bytes += clip.len();
                                lines.push(clip);
                                if !current_line_cut {
                                    truncated_lines += 1;
                                }
                            }
                            truncated = true;
                            has_more = true;
                            truncation_reason = Some("MAX_BYTES_REACHED".to_string());
                            break 'outer;
                        }
                        returned_bytes += current_line.len();
                        lines.push(std::mem::take(&mut current_line));
                    } else {
                        current_line.clear();
                    }
                    current_line_cut = false;
                    line_no += 1;
                } else if line_no >= start_line {
                    if current_line.len() + ch.len_utf8() <= max_line_bytes {
                        current_line.push(ch);
                    } else {
                        current_line_cut = true;
                    }
                }
            }

            match res {
                encoding_rs::CoderResult::InputEmpty => break,
                encoding_rs::CoderResult::OutputFull => continue,
            }
        }

        if last {
            if line_no >= start_line && (!current_line.is_empty() || current_line_cut) {
                if lines.len() >= max_lines {
                    has_more = true;
                    truncated = true;
                    if truncation_reason.is_none() {
                        truncation_reason = Some("MAX_LINES_REACHED".to_string());
                    }
                } else {
                    if current_line.ends_with('\r') {
                        current_line.pop();
                    }
                    if current_line_cut {
                        truncated = true;
                        truncated_lines += 1;
                        if truncation_reason.is_none() {
                            truncation_reason = Some("MAX_LINE_BYTES_REACHED".to_string());
                        }
                    }
                    if returned_bytes + current_line.len() <= max_bytes {
                        returned_bytes += current_line.len();
                        lines.push(current_line);
                    } else {
                        if lines.is_empty() {
                            let clip = truncate_utf8_bytes(&current_line, max_bytes).to_string();
                            returned_bytes += clip.len();
                            lines.push(clip);
                            if !current_line_cut {
                                truncated_lines += 1;
                            }
                        }
                        truncated = true;
                        has_more = true;
                        truncation_reason = Some("MAX_BYTES_REACHED".to_string());
                    }
                }
            }
            break;
        }
    }

    let returned_lines = lines.len();
    Ok(BudgetedPreview {
        file_name: file_name.to_string(),
        detected_encoding: detected_name.to_string(),
        start_line: Some(start_line),
        lines,
        has_more,
        truncated,
        truncated_lines,
        returned_bytes,
        returned_lines,
        truncation_reason,
    })
}

fn resolve_encoding_by_name(name: &str) -> &'static Encoding {
    match name.trim().to_ascii_uppercase().as_str() {
        "GB18030" => GB18030,
        "GBK" => GBK,
        "UTF-16LE" => UTF_16LE,
        "UTF-16BE" => UTF_16BE,
        "WINDOWS-1252" => WINDOWS_1252,
        _ => UTF_8,
    }
}

fn decode_line_bytes(bytes: &[u8], enc: &'static Encoding, was_truncated: bool) -> String {
    if enc == UTF_8 {
        if !was_truncated {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        // 若单行截断切在 UTF-8 多字节字符中间，退回到最后一个完整 UTF-8 字符边界
        let safe = trim_incomplete_utf8_tail(bytes);
        return String::from_utf8_lossy(safe).into_owned();
    }
    let (decoded, had_errors) = enc.decode_without_bom_handling(bytes);
    if was_truncated && had_errors && decoded.ends_with('\u{FFFD}') {
        let mut s = decoded.into_owned();
        while s.ends_with('\u{FFFD}') {
            s.pop();
        }
        return s;
    }
    decoded.into_owned()
}

fn trim_incomplete_utf8_tail(bytes: &[u8]) -> &[u8] {
    if std::str::from_utf8(bytes).is_ok() {
        return bytes;
    }
    let max_trim = bytes.len().min(3);
    for trim in 1..=max_trim {
        let candidate = &bytes[..bytes.len() - trim];
        if std::str::from_utf8(candidate).is_ok() {
            return candidate;
        }
    }
    bytes
}

fn count_newlines_in_chunk(chunk: &[u8], enc: &'static Encoding) -> usize {
    if enc == UTF_16LE {
        chunk
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pair| *pair == &[0x0A, 0x00])
            .count()
    } else if enc == UTF_16BE {
        chunk
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pair| *pair == &[0x00, 0x0A])
            .count()
    } else {
        chunk.iter().filter(|&&b| b == b'\n').count()
    }
}

fn decode_tail_buffer(bytes: &[u8], enc: &'static Encoding, starts_at_bof: bool) -> String {
    if enc == UTF_8 {
        let slice = if starts_at_bof {
            bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
        } else {
            bytes
        };
        return String::from_utf8_lossy(slice).into_owned();
    }
    if starts_at_bof {
        let (decoded, _, _) = enc.decode(bytes);
        decoded.into_owned()
    } else {
        let (decoded, _) = enc.decode_without_bom_handling(bytes);
        decoded.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::{FileInspectOptions, inspect_file_with_progress};
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn seeks_accurately_with_sparse_index_and_reads_tail() {
        let mut tmp = NamedTempFile::new().unwrap();
        for i in 1..=5000u64 {
            writeln!(tmp, "row-{i},val-{i}").unwrap();
        }
        tmp.flush().unwrap();

        let (report, index) =
            inspect_file_with_progress(tmp.path(), &FileInspectOptions::default(), None, |_| {})
                .unwrap();
        assert_eq!(report.line_count, 5000);
        assert!(index.offsets.len() >= 2);

        let jumped = preview_lines_with_index(tmp.path(), 4500, 3, Some(&index)).unwrap();
        assert_eq!(jumped.start_line, 4500);
        assert_eq!(
            jumped.lines,
            vec![
                "row-4500,val-4500",
                "row-4501,val-4501",
                "row-4502,val-4502"
            ]
        );
        assert!(jumped.has_more);

        let tail = preview_tail(tmp.path(), 3, Some(report.line_count)).unwrap();
        assert_eq!(tail.start_line, 4998);
        assert_eq!(
            tail.lines,
            vec![
                "row-4998,val-4998",
                "row-4999,val-4999",
                "row-5000,val-5000"
            ]
        );
    }

    #[test]
    fn budgeted_preview_truncates_overlong_lines_without_large_allocation() {
        let mut tmp = NamedTempFile::new().unwrap();
        // 写入 5 行每行 64 KiB 的超长行，测试 max_line_bytes = 256 与 max_bytes = 1024
        let long_line = "A".repeat(64 * 1024);
        for _ in 0..5 {
            writeln!(tmp, "{long_line}").unwrap();
        }
        tmp.flush().unwrap();

        let budget = ReadBudget {
            max_lines: 10,
            max_bytes: 1024,
            max_line_bytes: 256,
            max_duration_ms: 5_000,
        };
        let preview = preview_lines_budgeted(tmp.path(), 1, &budget, None).unwrap();
        assert!(preview.truncated);
        assert_eq!(preview.lines.len(), 4);
        assert_eq!(preview.returned_lines, 4);
        assert!(preview.returned_bytes <= budget.max_bytes);
        assert!(
            preview
                .lines
                .iter()
                .all(|l| l.len() <= budget.max_line_bytes)
        );
        assert!(preview.truncated_lines >= 4);

        let tail = preview_tail_budgeted(tmp.path(), &budget, None).unwrap();
        assert!(tail.truncated);
        assert!(tail.returned_bytes <= budget.max_bytes);
        assert!(tail.lines.iter().all(|l| l.len() <= budget.max_line_bytes));
    }

    #[test]
    fn budgeted_preview_decodes_gb18030_and_utf16le_cleanly() {
        let mut gbk_tmp = NamedTempFile::new().unwrap();
        let (encoded, _, _) =
            GB18030.encode("姓名,手机,金额\n张三,13812345678,100.00\n李四,13900001111,200.00\n");
        gbk_tmp.write_all(&encoded).unwrap();
        gbk_tmp.flush().unwrap();

        let budget = ReadBudget::default();
        let preview = preview_lines_budgeted(gbk_tmp.path(), 1, &budget, None).unwrap();
        assert_eq!(preview.detected_encoding, "GB18030");
        assert_eq!(preview.lines.len(), 3);
        assert_eq!(preview.lines[0], "姓名,手机,金额");
        assert_eq!(preview.lines[1], "张三,13812345678,100.00");

        let tail = preview_tail_budgeted(
            gbk_tmp.path(),
            &ReadBudget {
                max_lines: 1,
                ..ReadBudget::default()
            },
            None,
        )
        .unwrap();
        assert_eq!(tail.lines, vec!["李四,13900001111,200.00"]);

        // UTF-16LE 带 BOM
        let mut u16_tmp = NamedTempFile::new().unwrap();
        let mut u16_bytes = vec![0xFFu8, 0xFEu8];
        for unit in "编号,姓名\r\n1,王五\r\n".encode_utf16() {
            u16_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        u16_tmp.write_all(&u16_bytes).unwrap();
        u16_tmp.flush().unwrap();

        let u16_prev = preview_lines_budgeted(u16_tmp.path(), 1, &budget, None).unwrap();
        assert_eq!(u16_prev.detected_encoding, "UTF-16LE");
        assert_eq!(u16_prev.start_line, Some(1));
        assert_eq!(u16_prev.lines, vec!["编号,姓名", "1,王五"]);
    }

    #[test]
    fn budgeted_tail_returns_none_start_line_when_scanning_mid_file() {
        let mut big = NamedTempFile::new().unwrap();
        // 写入约 200 KiB 文本，超过单块 16 KiB 尾部读取窗口，确保 pos > 0
        for i in 1..=5000u64 {
            writeln!(big, "row-{i:05},payload-0123456789abcdef0123456789abcdef").unwrap();
        }
        big.flush().unwrap();

        let tail = preview_tail_budgeted(
            big.path(),
            &ReadBudget {
                max_lines: 3,
                max_bytes: 4096,
                max_line_bytes: 512,
                max_duration_ms: 5_000,
            },
            None,
        )
        .unwrap();
        assert_eq!(tail.start_line, None);
        assert_eq!(tail.lines.len(), 3);
        assert!(tail.lines[2].starts_with("row-05000,"));
        assert!(tail.has_more);

        // 短文件从文件头完整读取时返回精确 1-based start_line
        let mut short = NamedTempFile::new().unwrap();
        writeln!(short, "h1,h2").unwrap();
        writeln!(short, "a,1").unwrap();
        writeln!(short, "b,2").unwrap();
        short.flush().unwrap();

        let short_all = preview_tail_budgeted(short.path(), &ReadBudget::default(), None).unwrap();
        assert_eq!(short_all.start_line, Some(1));

        let short_last = preview_tail_budgeted(
            short.path(),
            &ReadBudget {
                max_lines: 1,
                ..ReadBudget::default()
            },
            None,
        )
        .unwrap();
        assert_eq!(short_last.start_line, Some(3));
        assert_eq!(short_last.lines, vec!["b,2"]);
    }
}
