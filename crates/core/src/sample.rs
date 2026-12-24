use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::inspect::InspectError;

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
    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut buf = Vec::with_capacity(4096);
    let start = start_line.max(1);
    let capped_limit = limit.clamp(1, 500);

    let mut current: u64 = 0;
    let mut lines = Vec::with_capacity(capped_limit);
    let mut has_more = false;

    loop {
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
        current += 1;
        if current < start {
            continue;
        }
        if lines.len() >= capped_limit {
            has_more = true;
            break;
        }
        let trimmed = buf
            .strip_suffix(b"\n")
            .unwrap_or(&buf)
            .strip_suffix(b"\r")
            .unwrap_or(buf.strip_suffix(b"\n").unwrap_or(&buf));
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
