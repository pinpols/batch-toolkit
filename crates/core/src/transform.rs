use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::atomic::{AtomicOutputFile, OutputTransaction, StagedFile};
use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{count_delimited_fields, FileInspectOptions, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::sidecar::{generate_chk_file, SidecarError};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TargetLineEnding {
    Lf,
    Crlf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanFileReport {
    pub clean_path: String,
    pub bad_path: String,
    pub total_lines: u64,
    pub clean_lines: u64,
    pub bad_lines: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizeOptions {
    pub output_path: String,
    pub target_line_ending: TargetLineEnding,
    #[serde(default = "default_true")]
    pub strip_utf8_bom: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizeReport {
    pub output_path: String,
    pub total_lines: u64,
    pub bytes_written: u64,
    pub stripped_bom: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitOptions {
    pub output_dir: String,
    /// 每个分片最大行数（与 `max_bytes` 至少填一个）。
    pub max_lines: Option<u64>,
    /// 每个分片最大字节数。
    pub max_bytes: Option<u64>,
    /// 是否在每个分片首行复制源文件的表头行。
    #[serde(default)]
    pub preserve_header: bool,
    /// 是否自动为每个分片生成对齐 `batch-platform` 的 `.chk` 文件。
    #[serde(default)]
    pub generate_chk: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitShardInfo {
    pub path: String,
    pub chk_path: Option<String>,
    pub line_count: u64,
    pub byte_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitReport {
    pub source_file: String,
    pub total_lines: u64,
    pub shard_count: usize,
    pub shards: Vec<SplitShardInfo>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeOptions {
    pub input_paths: Vec<String>,
    pub output_path: String,
    /// 合并时是否跳过第 2 个及之后文件的首行表头。
    #[serde(default)]
    pub skip_subsequent_headers: bool,
    /// 合并完成后是否自动生成 `.chk`。
    #[serde(default)]
    pub generate_chk: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeReport {
    pub output_path: String,
    pub chk_path: Option<String>,
    pub input_count: usize,
    pub total_lines: u64,
    pub total_bytes: u64,
    pub elapsed_ms: u64,
}

/// 一键流式坏行剥离：将合法行写出到 `clean_path`，异常行（非法 UTF-8 / 列数不匹配 / 定长不匹配）写出到 `bad_path`。
pub fn clean_file_with_progress<F>(
    path: &Path,
    clean_path: &Path,
    bad_path: &Path,
    options: &FileInspectOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<CleanFileReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    ensure_distinct_io_paths(&[path], &[clean_path, bad_path])?;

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
    let mut clean_atomic =
        AtomicOutputFile::create(clean_path).map_err(|source| InspectError::Io {
            path: clean_path.display().to_string(),
            source,
        })?;
    let mut bad_atomic = AtomicOutputFile::create(bad_path).map_err(|source| InspectError::Io {
        path: bad_path.display().to_string(),
        source,
    })?;
    let clean_writer = clean_atomic
        .writer_mut()
        .map_err(|source| InspectError::Io {
            path: clean_path.display().to_string(),
            source,
        })?;
    let bad_writer = bad_atomic.writer_mut().map_err(|source| InspectError::Io {
        path: bad_path.display().to_string(),
        source,
    })?;

    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);
    let mut buf = Vec::with_capacity(4096);
    let mut bytes_read: u64 = 0;
    let mut total_lines: u64 = 0;
    let mut clean_lines: u64 = 0;
    let mut bad_lines: u64 = 0;
    let mut expected_columns: Option<usize> = None;

    loop {
        if total_lines.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let n = read_line_bounded(&mut reader, &mut buf, DEFAULT_MAX_LINE_BYTES, path, cancel)?;
        if n == 0 {
            break;
        }
        bytes_read += n as u64;
        total_lines += 1;

        let mut content = trim_crlf(&buf);
        if total_lines == 1 && content.starts_with(&[0xEF, 0xBB, 0xBF]) {
            content = &content[3..];
        }

        let is_bad = if total_lines <= options.skip_header_lines {
            false
        } else {
            let fixed_bad = options.fixed_byte_width.is_some_and(|w| content.len() != w);
            match std::str::from_utf8(content) {
                Ok(text) => {
                    let col_bad = if let Some(delim) = options.delimiter {
                        let cols = count_delimited_fields(text, delim, options.csv_quoted);
                        let expected = *expected_columns.get_or_insert(cols);
                        cols != expected
                    } else {
                        false
                    };
                    fixed_bad || col_bad
                }
                Err(_) => true,
            }
        };

        if is_bad {
            bad_lines += 1;
            bad_writer
                .write_all(&buf)
                .map_err(|source| InspectError::Io {
                    path: bad_path.display().to_string(),
                    source,
                })?;
        } else {
            clean_lines += 1;
            clean_writer
                .write_all(&buf)
                .map_err(|source| InspectError::Io {
                    path: clean_path.display().to_string(),
                    source,
                })?;
        }

        emitter.maybe_emit(bytes_read, total_lines);
    }

    let clean_staged = clean_atomic
        .finish_staged()
        .map_err(|source| InspectError::Io {
            path: clean_path.display().to_string(),
            source,
        })?;
    let bad_staged = bad_atomic
        .finish_staged()
        .map_err(|source| InspectError::Io {
            path: bad_path.display().to_string(),
            source,
        })?;
    OutputTransaction::commit(&[path], vec![clean_staged, bad_staged])?;

    emitter.finish(bytes_read, total_lines);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);

    Ok(CleanFileReport {
        clean_path: clean_path.display().to_string(),
        bad_path: bad_path.display().to_string(),
        total_lines,
        clean_lines,
        bad_lines,
        elapsed_ms,
    })
}

/// 流式去除 UTF-8 BOM 并规范化换行符（LF / CRLF）。
pub fn normalize_file_with_progress<F>(
    path: &Path,
    options: &NormalizeOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<NormalizeReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    ensure_distinct_io_paths(&[path], &[Path::new(&options.output_path)])?;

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
    let mut atomic_out =
        AtomicOutputFile::create(Path::new(&options.output_path)).map_err(|source| {
            InspectError::Io {
                path: options.output_path.clone(),
                source,
            }
        })?;
    let writer = atomic_out.writer_mut().map_err(|source| InspectError::Io {
        path: options.output_path.clone(),
        source,
    })?;

    let eol: &[u8] = match options.target_line_ending {
        TargetLineEnding::Lf => b"\n",
        TargetLineEnding::Crlf => b"\r\n",
    };

    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);
    let mut buf = Vec::with_capacity(4096);
    let mut bytes_read: u64 = 0;
    let mut bytes_written: u64 = 0;
    let mut total_lines: u64 = 0;
    let mut stripped_bom = false;

    loop {
        if total_lines.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let n = read_line_bounded(&mut reader, &mut buf, DEFAULT_MAX_LINE_BYTES, path, cancel)?;
        if n == 0 {
            break;
        }
        bytes_read += n as u64;
        total_lines += 1;

        let mut content = trim_crlf(&buf);
        if total_lines == 1 && options.strip_utf8_bom && content.starts_with(&[0xEF, 0xBB, 0xBF]) {
            content = &content[3..];
            stripped_bom = true;
        }

        writer
            .write_all(content)
            .map_err(|source| InspectError::Io {
                path: options.output_path.clone(),
                source,
            })?;
        writer.write_all(eol).map_err(|source| InspectError::Io {
            path: options.output_path.clone(),
            source,
        })?;
        bytes_written += (content.len() + eol.len()) as u64;
        emitter.maybe_emit(bytes_read, total_lines);
    }

    atomic_out.commit().map_err(|source| InspectError::Io {
        path: options.output_path.clone(),
        source,
    })?;
    emitter.finish(bytes_read, total_lines);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);

    Ok(NormalizeReport {
        output_path: options.output_path.clone(),
        total_lines,
        bytes_written,
        stripped_bom,
        elapsed_ms,
    })
}

/// 按行数或字节上限流式切分大文件（可选保留表头并自动生成分片 `.chk`）。
pub fn split_file_with_progress<F>(
    path: &Path,
    options: &SplitOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<SplitReport, SidecarError>
where
    F: FnMut(TaskProgress),
{
    let max_lines = options.max_lines.filter(|&v| v > 0);
    let max_bytes = options.max_bytes.filter(|&v| v > 0);
    if max_lines.is_none() && max_bytes.is_none() {
        return Err(SidecarError::InvalidFormat(
            "split 必须至少指定 maxLines 或 maxBytes 之一（且大于 0）".to_string(),
        ));
    }

    let out_dir = Path::new(&options.output_dir);
    fs::create_dir_all(out_dir).map_err(|source| SidecarError::Io {
        path: options.output_dir.clone(),
        source,
    })?;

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

    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "part".to_string());
    let ext = path
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();

    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);
    let mut buf = Vec::with_capacity(4096);
    let mut bytes_read: u64 = 0;
    let mut total_lines: u64 = 0;
    let mut header_bytes: Option<Vec<u8>> = None;

    let mut shards: Vec<SplitShardInfo> = Vec::new();
    let mut staged_files: Vec<StagedFile> = Vec::new();
    let mut current_shard: Option<(PathBuf, AtomicOutputFile, u64, u64)> = None;
    let mut shard_index: usize = 0;

    loop {
        if total_lines.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(SidecarError::Inspect(InspectError::Cancelled));
        }
        let n = read_line_bounded(&mut reader, &mut buf, DEFAULT_MAX_LINE_BYTES, path, cancel)
            .map_err(SidecarError::Inspect)?;
        if n == 0 {
            break;
        }
        bytes_read += n as u64;
        total_lines += 1;

        if total_lines == 1 && options.preserve_header {
            header_bytes = Some(buf.clone());
            emitter.maybe_emit(bytes_read, total_lines);
            continue;
        }

        let need_rotate = match current_shard {
            None => true,
            Some((_, _, lines, bytes)) => {
                let over_lines = max_lines.is_some_and(|limit| lines >= limit);
                let over_bytes =
                    max_bytes.is_some_and(|limit| bytes + (n as u64) > limit && lines > 0);
                over_lines || over_bytes
            }
        };

        if need_rotate {
            if let Some((shard_path, atomic, lines, bytes)) = current_shard.take() {
                let staged = atomic.finish_staged().map_err(|source| SidecarError::Io {
                    path: shard_path.display().to_string(),
                    source,
                })?;
                staged_files.push(staged);
                shards.push(SplitShardInfo {
                    path: shard_path.display().to_string(),
                    chk_path: None,
                    line_count: lines,
                    byte_size: bytes,
                });
            }
            shard_index += 1;
            let shard_path = out_dir.join(format!("{stem}.part{shard_index:04}{ext}"));
            let chk_target = PathBuf::from(format!("{}.chk", shard_path.display()));
            if options.generate_chk {
                ensure_distinct_io_paths(&[path], &[&shard_path, &chk_target])
                    .map_err(SidecarError::Inspect)?;
            } else {
                ensure_distinct_io_paths(&[path], &[&shard_path]).map_err(SidecarError::Inspect)?;
            }
            let mut atomic =
                AtomicOutputFile::create(&shard_path).map_err(|source| SidecarError::Io {
                    path: shard_path.display().to_string(),
                    source,
                })?;
            let mut init_lines = 0u64;
            let mut init_bytes = 0u64;
            if let Some(ref hdr) = header_bytes {
                let writer = atomic.writer_mut().map_err(|source| SidecarError::Io {
                    path: shard_path.display().to_string(),
                    source,
                })?;
                writer.write_all(hdr).map_err(|source| SidecarError::Io {
                    path: shard_path.display().to_string(),
                    source,
                })?;
                init_lines += 1;
                init_bytes += hdr.len() as u64;
            }
            current_shard = Some((shard_path, atomic, init_lines, init_bytes));
        }

        if let Some((ref shard_path, ref mut atomic, ref mut lines, ref mut bytes)) = current_shard
        {
            let writer = atomic.writer_mut().map_err(|source| SidecarError::Io {
                path: shard_path.display().to_string(),
                source,
            })?;
            writer.write_all(&buf).map_err(|source| SidecarError::Io {
                path: shard_path.display().to_string(),
                source,
            })?;
            *lines += 1;
            *bytes += n as u64;
        }

        emitter.maybe_emit(bytes_read, total_lines);
    }

    if let Some((shard_path, atomic, lines, bytes)) = current_shard.take() {
        let staged = atomic.finish_staged().map_err(|source| SidecarError::Io {
            path: shard_path.display().to_string(),
            source,
        })?;
        staged_files.push(staged);
        shards.push(SplitShardInfo {
            path: shard_path.display().to_string(),
            chk_path: None,
            line_count: lines,
            byte_size: bytes,
        });
    }

    // 若需为每个分片生成 .chk，先统一校验全部「分片 + 派生 .chk」之间及与源文件无冲突，再提交事务
    if options.generate_chk {
        let mut all_targets: Vec<PathBuf> = Vec::with_capacity(shards.len() * 2);
        for s in &shards {
            all_targets.push(PathBuf::from(&s.path));
            all_targets.push(PathBuf::from(format!("{}.chk", s.path)));
        }
        let target_refs: Vec<&Path> = all_targets.iter().map(PathBuf::as_path).collect();
        ensure_distinct_io_paths(&[path], &target_refs).map_err(SidecarError::Inspect)?;
    }

    // 所有分片均已写毕且全部通过路径冲突检查后，再执行多文件原子事务提交（失败自动保留已有历史分片）
    OutputTransaction::commit(&[path], staged_files).map_err(SidecarError::Inspect)?;

    if options.generate_chk {
        for shard in &mut shards {
            let (p, _) = generate_chk_file(Path::new(&shard.path), None)?;
            shard.chk_path = Some(p.display().to_string());
        }
    }

    emitter.finish(bytes_read, total_lines);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);

    Ok(SplitReport {
        source_file: path.display().to_string(),
        total_lines,
        shard_count: shards.len(),
        shards,
        elapsed_ms,
    })
}

/// 按顺序流式合并多个文件（可选去重后续文件表头并自动生成 `.chk`）。
pub fn merge_files_with_progress<F>(
    options: &MergeOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<MergeReport, SidecarError>
where
    F: FnMut(TaskProgress),
{
    if options.input_paths.is_empty() {
        return Err(SidecarError::InvalidFormat(
            "merge 至少需要 1 个输入文件".to_string(),
        ));
    }

    let mut total_input_bytes: u64 = 0;
    for p in &options.input_paths {
        total_input_bytes += fs::metadata(p)
            .map_err(|source| SidecarError::Io {
                path: p.clone(),
                source,
            })?
            .len();
    }

    let out_path = Path::new(&options.output_path);
    let input_refs: Vec<&Path> = options.input_paths.iter().map(Path::new).collect();
    if options.generate_chk {
        let chk_target = PathBuf::from(format!("{}.chk", out_path.display()));
        ensure_distinct_io_paths(&input_refs, &[out_path, &chk_target])
            .map_err(SidecarError::Inspect)?;
    } else {
        ensure_distinct_io_paths(&input_refs, &[out_path]).map_err(SidecarError::Inspect)?;
    }

    let mut atomic_out = AtomicOutputFile::create(out_path).map_err(|source| SidecarError::Io {
        path: options.output_path.clone(),
        source,
    })?;
    let writer = atomic_out.writer_mut().map_err(|source| SidecarError::Io {
        path: options.output_path.clone(),
        source,
    })?;

    let mut emitter = ProgressEmitter::new(total_input_bytes, on_progress);
    let mut buf = Vec::with_capacity(4096);
    let mut bytes_read: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_lines: u64 = 0;

    for (file_idx, input) in options.input_paths.iter().enumerate() {
        let f = File::open(input).map_err(|source| SidecarError::Io {
            path: input.clone(),
            source,
        })?;
        let mut reader = BufReader::with_capacity(256 * 1024, f);
        let mut local_line: u64 = 0;

        loop {
            if total_lines.is_multiple_of(256) && is_cancelled(cancel) {
                return Err(SidecarError::Inspect(InspectError::Cancelled));
            }
            let n = read_line_bounded(
                &mut reader,
                &mut buf,
                DEFAULT_MAX_LINE_BYTES,
                Path::new(input),
                cancel,
            )
            .map_err(SidecarError::Inspect)?;
            if n == 0 {
                break;
            }
            bytes_read += n as u64;
            local_line += 1;

            if file_idx > 0 && local_line == 1 && options.skip_subsequent_headers {
                continue;
            }
            writer.write_all(&buf).map_err(|source| SidecarError::Io {
                path: options.output_path.clone(),
                source,
            })?;
            total_lines += 1;
            total_bytes += n as u64;
            emitter.maybe_emit(bytes_read, total_lines);
        }
    }

    atomic_out.commit().map_err(|source| SidecarError::Io {
        path: options.output_path.clone(),
        source,
    })?;

    let chk_path = if options.generate_chk {
        let (p, _) = generate_chk_file(out_path, None)?;
        Some(p.display().to_string())
    } else {
        None
    };

    emitter.finish(bytes_read, total_lines);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);

    Ok(MergeReport {
        output_path: options.output_path.clone(),
        chk_path,
        input_count: options.input_paths.len(),
        total_lines,
        total_bytes,
        elapsed_ms,
    })
}

fn trim_crlf(buf: &[u8]) -> &[u8] {
    let without_lf = buf.strip_suffix(b"\n").unwrap_or(buf);
    without_lf.strip_suffix(b"\r").unwrap_or(without_lf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn cleans_bad_rows_and_normalizes_bom_crlf() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("raw.csv");
        let clean = dir.path().join("raw.clean.csv");
        let bad = dir.path().join("raw.bad.csv");
        let mut bytes = Vec::from([0xEF, 0xBB, 0xBF]);
        bytes.extend_from_slice(b"id,name\r\n1,alice\r\n2\r\n3,charlie\r\n");
        fs::write(&src, bytes).unwrap();

        let report = clean_file_with_progress(
            &src,
            &clean,
            &bad,
            &FileInspectOptions {
                delimiter: Some(','),
                ..Default::default()
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(report.clean_lines, 3);
        assert_eq!(report.bad_lines, 1);

        let norm = dir.path().join("norm.csv");
        let norm_rep = normalize_file_with_progress(
            &clean,
            &NormalizeOptions {
                output_path: norm.display().to_string(),
                target_line_ending: TargetLineEnding::Lf,
                strip_utf8_bom: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert!(norm_rep.stripped_bom);
        assert_eq!(fs::read(&norm).unwrap(), b"id,name\n1,alice\n3,charlie\n");
    }

    #[test]
    fn splits_with_header_and_chk_then_merges_back() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("orders.csv");
        fs::write(&src, "id,amt\n1,10\n2,20\n3,30\n4,40\n5,50\n").unwrap();

        let split_dir = dir.path().join("shards");
        let split = split_file_with_progress(
            &src,
            &SplitOptions {
                output_dir: split_dir.display().to_string(),
                max_lines: Some(3),
                max_bytes: None,
                preserve_header: true,
                generate_chk: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(split.shard_count, 3);
        assert!(split.shards.iter().all(|s| s.chk_path.is_some()));

        let merged = dir.path().join("merged.csv");
        let merge = merge_files_with_progress(
            &MergeOptions {
                input_paths: split.shards.iter().map(|s| s.path.clone()).collect(),
                output_path: merged.display().to_string(),
                skip_subsequent_headers: true,
                generate_chk: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(merge.total_lines, 6);
        assert!(merge.chk_path.is_some());
        assert_eq!(
            fs::read_to_string(&merged).unwrap(),
            fs::read_to_string(&src).unwrap()
        );
    }

    #[cfg(unix)]
    #[test]
    fn split_rejects_shard_path_colliding_with_source_via_hardlink() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("raw.csv");
        let original = "id,amt\n1,10\n2,20\n3,30\n";
        fs::write(&src, original).unwrap();

        let shard_dir = dir.path().join("out");
        fs::create_dir_all(&shard_dir).unwrap();
        let colliding_shard = shard_dir.join("raw.part0001.csv");
        if fs::hard_link(&src, &colliding_shard).is_ok() {
            let err = split_file_with_progress(
                &src,
                &SplitOptions {
                    output_dir: shard_dir.display().to_string(),
                    max_lines: Some(2),
                    max_bytes: None,
                    preserve_header: false,
                    generate_chk: false,
                },
                None,
                |_| {},
            )
            .unwrap_err();
            assert!(err.to_string().contains("同一文件"));
            assert_eq!(fs::read_to_string(&src).unwrap(), original);
        }
    }

    #[cfg(unix)]
    #[test]
    fn split_failure_on_second_shard_preserves_existing_first_shard() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("raw.csv");
        let original = "id,amt\n1,10\n2,20\n3,30\n";
        fs::write(&src, original).unwrap();

        let shard_dir = dir.path().join("out");
        fs::create_dir_all(&shard_dir).unwrap();
        let existing_p1 = shard_dir.join("raw.part0001.csv");
        fs::write(&existing_p1, "HISTORICAL_SHARD_1\n").unwrap();
        let colliding_p2 = shard_dir.join("raw.part0002.csv");
        if fs::hard_link(&src, &colliding_p2).is_ok() {
            let err = split_file_with_progress(
                &src,
                &SplitOptions {
                    output_dir: shard_dir.display().to_string(),
                    max_lines: Some(2),
                    max_bytes: None,
                    preserve_header: false,
                    generate_chk: false,
                },
                None,
                |_| {},
            )
            .unwrap_err();
            assert!(err.to_string().contains("同一文件"));
            assert_eq!(fs::read_to_string(&src).unwrap(), original);
            assert_eq!(
                fs::read_to_string(&existing_p1).unwrap(),
                "HISTORICAL_SHARD_1\n"
            );
        }
    }
}
