//! 有界行读取器：防止超长单行或无换行符大文件无限增长内存，并在读取期间响应取消令牌。

use std::io::BufRead;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::inspect::InspectError;
use crate::progress::is_cancelled;

/// 默认单行最大字节上限（16 MiB），确保单行缓冲也严格低于 32 MB 常驻内存目标。
pub const DEFAULT_MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
/// 当行缓冲区容量超过 1 MiB 且本行结束后收缩回 64 KiB，防止偶发长行永久抬高 RSS。
const SHRINK_THRESHOLD: usize = 1024 * 1024;
const SHRINK_TARGET: usize = 64 * 1024;

/// 流式读取单行（含 `\n`），严格限制单行字节上限并按缓冲块检查取消令牌。
pub fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_line_bytes: usize,
    source_path: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<usize, InspectError> {
    buf.clear();
    if buf.capacity() > SHRINK_THRESHOLD {
        buf.shrink_to(SHRINK_TARGET);
    }

    let mut total_read = 0usize;
    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let available = reader.fill_buf().map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
        if available.is_empty() {
            return Ok(total_read);
        }

        let (take, found_nl) = match available.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (available.len(), false),
        };

        if total_read + take > max_line_bytes {
            return Err(InspectError::InvalidOption(format!(
                "单行长度超过上限（{} 字节），请检查文件是否缺少换行符或为二进制文件: {}",
                max_line_bytes,
                source_path.display()
            )));
        }

        buf.extend_from_slice(&available[..take]);
        reader.consume(take);
        total_read += take;

        if found_nl {
            return Ok(total_read);
        }
    }
}

/// 零堆分配有界跳过单行（含 `\n`）：用于预览跳过前置行等场景，即使跳过超长行也不分配大内存，
/// 且同样强制执行 `max_line_bytes` 上限与取消检查。
pub fn skip_line_bounded<R: BufRead>(
    reader: &mut R,
    max_line_bytes: usize,
    source_path: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<usize, InspectError> {
    let mut total_skipped = 0usize;
    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let available = reader.fill_buf().map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
        if available.is_empty() {
            return Ok(total_skipped);
        }

        let (take, found_nl) = match available.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (available.len(), false),
        };

        if total_skipped + take > max_line_bytes {
            return Err(InspectError::InvalidOption(format!(
                "单行长度超过上限（{} 字节），请检查文件是否缺少换行符或为二进制文件: {}",
                max_line_bytes,
                source_path.display()
            )));
        }

        reader.consume(take);
        total_skipped += take;

        if found_nl {
            return Ok(total_skipped);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_normal_lines_and_rejects_oversized_line() {
        let mut cursor = Cursor::new(b"hello\nworld\n".to_vec());
        let mut buf = Vec::new();
        let p = Path::new("mem.txt");

        assert_eq!(
            read_line_bounded(&mut cursor, &mut buf, 16, p, None).unwrap(),
            6
        );
        assert_eq!(buf, b"hello\n");
        assert_eq!(
            read_line_bounded(&mut cursor, &mut buf, 16, p, None).unwrap(),
            6
        );
        assert_eq!(buf, b"world\n");
        assert_eq!(
            read_line_bounded(&mut cursor, &mut buf, 16, p, None).unwrap(),
            0
        );

        let mut big = Cursor::new(vec![b'a'; 100]);
        assert!(read_line_bounded(&mut big, &mut buf, 32, p, None).is_err());
    }
}
