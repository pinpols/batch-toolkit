use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::bounded_read::{read_line_bounded, skip_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{InspectError, SparseLineIndex};

const TAIL_CHUNK_SIZE: u64 = 64 * 1024;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::{inspect_file_with_progress, FileInspectOptions};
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
}
