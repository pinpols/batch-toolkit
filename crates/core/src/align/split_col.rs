use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use sha2::{Digest, Sha256};

use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{split_delimited_fields, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::{
    trim_line_ending, ColumnSplitGroup, ColumnSplitOptions, ColumnSplitReport, IO_BUF_CAPACITY,
};

/// 业务分组键：将真实空值与字面量 `"_EMPTY_"` 彻底隔离，杜绝语义混用。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum GroupKey {
    Empty,
    Value(String),
}

impl GroupKey {
    fn display_key(&self) -> String {
        match self {
            GroupKey::Empty => String::new(),
            GroupKey::Value(v) => v.clone(),
        }
    }
}

/// 将原始业务分组值转换为安全文件名候选片段（实际物理文件名仍会经由反向映射表强制去重）。
fn build_candidate_stem(key: &GroupKey) -> String {
    let trimmed = match key {
        GroupKey::Empty => return "empty".to_string(),
        GroupKey::Value(v) => v.trim(),
    };
    let is_pure_ascii = trimmed.len() <= 40
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if is_pure_ascii {
        return trimmed.to_string();
    }
    let mut prefix = String::with_capacity(24);
    for ch in trimmed.chars().take(24) {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            prefix.push(ch);
        }
    }
    let digest = Sha256::digest(trimmed.as_bytes());
    let short_hash = format!(
        "{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    );
    if prefix.is_empty() {
        format!("g_{short_hash}")
    } else {
        format!("{prefix}_{short_hash}")
    }
}

/// 在大小写不敏感文件系统（macOS/Windows）与 ASCII/哈希碰撞场景下强制分配全局唯一物理文件名。
fn allocate_unique_group_path(
    output_dir: &Path,
    file_prefix: &str,
    ext: &str,
    key: &GroupKey,
    claimed_lower_names: &mut HashSet<String>,
) -> PathBuf {
    let base_stem = build_candidate_stem(key);
    let mut suffix = 1usize;
    loop {
        let candidate_name = if suffix == 1 {
            format!("{file_prefix}{base_stem}.{ext}")
        } else {
            format!("{file_prefix}{base_stem}_{suffix}.{ext}")
        };
        if claimed_lower_names.insert(candidate_name.to_lowercase()) {
            return output_dir.join(candidate_name);
        }
        suffix += 1;
    }
}

/// 按指定列值流式分组拆分，使用 LRU 句柄池保证高基数列也不耗尽文件描述符。
pub fn split_by_column_with_progress<F>(
    source_path: &Path,
    output_dir: &Path,
    options: &ColumnSplitOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<ColumnSplitReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    if options.column_index == 0 {
        return Err(InspectError::InvalidOption(
            "column_index 必须为 >= 1 的列序号".to_string(),
        ));
    }
    fs::create_dir_all(output_dir).map_err(|source| InspectError::Io {
        path: output_dir.display().to_string(),
        source,
    })?;

    let started = Instant::now();
    let total_bytes = fs::metadata(source_path)
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?
        .len();
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("txt");
    let max_open = options.max_open_files.clamp(4, 256);

    let file = File::open(source_path).map_err(|source| InspectError::Io {
        path: source_path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    let mut header_bytes: Option<Vec<u8>> = None;
    let mut writers: HashMap<GroupKey, BufWriter<File>> = HashMap::new();
    let mut lru: VecDeque<GroupKey> = VecDeque::new();
    let mut group_meta: HashMap<GroupKey, (PathBuf, u64)> = HashMap::new();
    let mut claimed_lower_names: HashSet<String> = HashSet::new();

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut line_no: u64 = 0;
    let mut total_data_lines: u64 = 0;
    let mut processed_bytes: u64 = 0;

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
        line_no += 1;

        let content = trim_line_ending(&raw);
        if line_no == 1 && options.has_header {
            header_bytes = Some(content.to_vec());
            continue;
        }

        total_data_lines += 1;
        let text = String::from_utf8_lossy(content);
        let fields = split_delimited_fields(&text, options.delimiter, options.csv_quoted);
        let raw_key = fields
            .get(options.column_index - 1)
            .map(String::as_str)
            .unwrap_or("")
            .trim();
        let group_key = if raw_key.is_empty() {
            GroupKey::Empty
        } else {
            GroupKey::Value(raw_key.to_string())
        };

        let is_new_group = !group_meta.contains_key(&group_key);
        let target_path = if let Some((existing_path, _)) = group_meta.get(&group_key) {
            existing_path.clone()
        } else {
            let p = allocate_unique_group_path(
                output_dir,
                &options.file_prefix,
                ext,
                &group_key,
                &mut claimed_lower_names,
            );
            ensure_distinct_io_paths(&[source_path], &[&p])?;
            group_meta.insert(group_key.clone(), (p.clone(), 0));
            p
        };

        if !writers.contains_key(&group_key) {
            if writers.len() >= max_open {
                if let Some(evict_key) = lru.pop_front() {
                    if let Some(mut w) = writers.remove(&evict_key) {
                        w.flush().map_err(|source| InspectError::Io {
                            path: output_dir.display().to_string(),
                            source,
                        })?;
                    }
                }
            }
            let out_file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(is_new_group)
                .append(!is_new_group)
                .open(&target_path)
                .map_err(|source| InspectError::Io {
                    path: target_path.display().to_string(),
                    source,
                })?;
            let mut bw = BufWriter::with_capacity(32 * 1024, out_file);
            if is_new_group {
                if let Some(ref hdr) = header_bytes {
                    bw.write_all(hdr)
                        .and_then(|()| bw.write_all(b"\n"))
                        .map_err(|source| InspectError::Io {
                            path: target_path.display().to_string(),
                            source,
                        })?;
                }
            }
            writers.insert(group_key.clone(), bw);
            lru.push_back(group_key.clone());
        }

        if let Some(bw) = writers.get_mut(&group_key) {
            bw.write_all(content)
                .and_then(|()| bw.write_all(b"\n"))
                .map_err(|source| InspectError::Io {
                    path: target_path.display().to_string(),
                    source,
                })?;
        }
        if let Some((_, count)) = group_meta.get_mut(&group_key) {
            *count += 1;
        }

        emitter.maybe_emit(processed_bytes, total_data_lines);
    }

    for (key, mut bw) in writers {
        bw.flush().map_err(|source| InspectError::Io {
            path: group_meta
                .get(&key)
                .map(|(p, _)| p.display().to_string())
                .unwrap_or_else(|| output_dir.display().to_string()),
            source,
        })?;
    }

    let mut groups: Vec<ColumnSplitGroup> = group_meta
        .into_iter()
        .map(|(key, (path, lines))| ColumnSplitGroup {
            key: key.display_key(),
            path: path.display().to_string(),
            lines,
        })
        .collect();
    groups.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.key.cmp(&b.key)));

    emitter.finish(total_bytes, total_data_lines);

    Ok(ColumnSplitReport {
        source_path: source_path.display().to_string(),
        output_dir: output_dir.display().to_string(),
        total_data_lines,
        group_count: groups.len(),
        groups,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}
