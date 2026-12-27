use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::atomic::{AtomicOutputFile, OutputTransaction};
use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{split_delimited_fields, InspectError, LineIssue};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};
use crate::sidecar::{stage_chk_for_staged_file, ChkGenerateOptions};

const IO_BUF_SIZE: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GzipInspectOptions {
    pub delimiter: Option<char>,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default = "default_max_issues")]
    pub max_issues: usize,
}

fn default_true() -> bool {
    true
}

fn default_max_issues() -> usize {
    50
}

impl Default for GzipInspectOptions {
    fn default() -> Self {
        Self {
            delimiter: Some(','),
            csv_quoted: true,
            max_issues: 50,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GzipInspectReport {
    pub file_path: String,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub compressed_sha256: String,
    pub uncompressed_sha256: String,
    pub line_count: u64,
    pub invalid_utf8_lines: u64,
    pub format_mismatch_lines: u64,
    pub expected_columns: Option<usize>,
    pub issues: Vec<LineIssue>,
    pub healthy: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GzipTransformReport {
    pub input_path: String,
    pub output_path: String,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub output_sha256: String,
    pub chk_path: Option<String>,
    pub elapsed_ms: u64,
}

fn map_io(path: &Path, source: std::io::Error) -> InspectError {
    InspectError::Io {
        path: path.display().to_string(),
        source,
    }
}

/// 包装 Reader，在流式解压同时计算压缩态原始字节 SHA-256 与读取进度。
struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
    bytes_read: u64,
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.hasher.update(&buf[..n]);
            self.bytes_read += n as u64;
        }
        Ok(n)
    }
}

/// 零临时文件流式直检 `.gz` 压缩大文件，同时产出压缩态与解压态双 SHA-256。
pub fn inspect_gzip_with_progress<F>(
    path: &Path,
    options: &GzipInspectOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<GzipInspectReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let compressed_bytes = std::fs::metadata(path).map_err(|e| map_io(path, e))?.len();
    let raw_reader = HashingReader {
        inner: BufReader::with_capacity(
            IO_BUF_SIZE,
            File::open(path).map_err(|e| map_io(path, e))?,
        ),
        hasher: Sha256::new(),
        bytes_read: 0,
    };
    let mut reader = BufReader::with_capacity(IO_BUF_SIZE, GzDecoder::new(raw_reader));
    let mut emitter = ProgressEmitter::new(compressed_bytes, on_progress);

    let mut plain_hasher = Sha256::new();
    let mut uncompressed_bytes: u64 = 0;
    let mut line_count: u64 = 0;
    let mut invalid_utf8_lines: u64 = 0;
    let mut format_mismatch_lines: u64 = 0;
    let mut expected_columns: Option<usize> = None;
    let mut issues = Vec::new();
    let mut raw_buf = Vec::with_capacity(4096);

    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let n = read_line_bounded(
            &mut reader,
            &mut raw_buf,
            DEFAULT_MAX_LINE_BYTES,
            path,
            cancel,
        )?;
        if n == 0 {
            break;
        }
        plain_hasher.update(&raw_buf);
        uncompressed_bytes += n as u64;
        line_count += 1;

        let trimmed = raw_buf
            .strip_suffix(b"\r\n")
            .or_else(|| raw_buf.strip_suffix(b"\n"))
            .unwrap_or(&raw_buf);

        let line_slice = if line_count == 1 {
            trimmed.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(trimmed)
        } else {
            trimmed
        };

        if let Ok(text) = std::str::from_utf8(line_slice) {
            if let Some(delim) = options.delimiter {
                if !text.is_empty() {
                    let cols = split_delimited_fields(text, delim, options.csv_quoted).len();
                    match expected_columns {
                        None => expected_columns = Some(cols),
                        Some(exp) if cols != exp => {
                            format_mismatch_lines += 1;
                            if issues.len() < options.max_issues {
                                issues.push(LineIssue {
                                    line_number: line_count,
                                    kind: "COLUMN_COUNT_MISMATCH".to_string(),
                                    detail: format!("期望 {exp} 列，实际 {cols} 列"),
                                });
                            }
                        }
                        Some(_) => {}
                    }
                }
            }
        } else {
            invalid_utf8_lines += 1;
            if issues.len() < options.max_issues {
                issues.push(LineIssue {
                    line_number: line_count,
                    kind: "INVALID_UTF8".to_string(),
                    detail: "压缩流内包含非法 UTF-8 字节序列".to_string(),
                });
            }
        }

        emitter.maybe_emit(reader.get_ref().get_ref().bytes_read, line_count);
    }

    let raw_inner = reader.into_inner().into_inner();
    let compressed_sha256 = format!("{:x}", raw_inner.hasher.finalize());
    let uncompressed_sha256 = format!("{:x}", plain_hasher.finalize());
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(compressed_bytes);
    emitter.finish(compressed_bytes, line_count);

    Ok(GzipInspectReport {
        file_path: path.to_string_lossy().to_string(),
        compressed_bytes,
        uncompressed_bytes,
        compressed_sha256,
        uncompressed_sha256,
        line_count,
        invalid_utf8_lines,
        format_mismatch_lines,
        expected_columns,
        issues,
        healthy: invalid_utf8_lines == 0 && format_mismatch_lines == 0,
        elapsed_ms,
    })
}

/// 流式压缩文件为 `.gz`（可选自动生成 `.chk`）。
pub fn compress_gzip_with_progress<F>(
    input_path: &Path,
    output_path: &Path,
    gen_chk: bool,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<GzipTransformReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    if gen_chk {
        let chk_target = std::path::PathBuf::from(format!("{}.chk", output_path.display()));
        ensure_distinct_io_paths(&[input_path], &[output_path, &chk_target])?;
    } else {
        ensure_distinct_io_paths(&[input_path], &[output_path])?;
    }
    let input_bytes = std::fs::metadata(input_path)
        .map_err(|e| map_io(input_path, e))?
        .len();
    let mut reader = BufReader::with_capacity(
        IO_BUF_SIZE,
        File::open(input_path).map_err(|e| map_io(input_path, e))?,
    );
    let mut atomic_out =
        AtomicOutputFile::create(output_path).map_err(|e| map_io(output_path, e))?;
    let writer = atomic_out
        .writer_mut()
        .map_err(|e| map_io(output_path, e))?;
    let mut encoder = GzEncoder::new(writer, Compression::default());
    let mut emitter = ProgressEmitter::new(input_bytes, on_progress);

    let mut buf = vec![0u8; IO_BUF_SIZE];
    let mut read_total: u64 = 0;
    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let n = reader.read(&mut buf).map_err(|e| map_io(input_path, e))?;
        if n == 0 {
            break;
        }
        encoder
            .write_all(&buf[..n])
            .map_err(|e| map_io(output_path, e))?;
        read_total += n as u64;
        emitter.maybe_emit(read_total, 0);
    }
    let _ = encoder.finish().map_err(|e| map_io(output_path, e))?;
    let staged_out = atomic_out
        .finish_staged()
        .map_err(|e| map_io(output_path, e))?;
    let output_bytes = std::fs::metadata(staged_out.tmp_path())
        .map_err(|e| map_io(output_path, e))?
        .len();
    let output_sha256 = sha256_file(staged_out.tmp_path())?;
    let mut tx_files = vec![staged_out];
    let chk_path = if gen_chk {
        let (staged_chk, _) =
            stage_chk_for_staged_file(&tx_files[0], &ChkGenerateOptions::default(), cancel)
                .map_err(|e| InspectError::Io {
                    path: output_path.display().to_string(),
                    source: std::io::Error::other(e.to_string()),
                })?;
        let p = staged_chk.target_path().to_string_lossy().to_string();
        tx_files.push(staged_chk);
        Some(p)
    } else {
        None
    };
    OutputTransaction::commit(&[input_path], tx_files)?;
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(input_bytes);
    emitter.finish(input_bytes, 0);

    Ok(GzipTransformReport {
        input_path: input_path.to_string_lossy().to_string(),
        output_path: output_path.to_string_lossy().to_string(),
        input_bytes,
        output_bytes,
        output_sha256,
        chk_path,
        elapsed_ms,
    })
}

/// 流式解压 `.gz` 文件（可选自动生成 `.chk`）。
pub fn decompress_gzip_with_progress<F>(
    input_path: &Path,
    output_path: &Path,
    gen_chk: bool,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<GzipTransformReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    if gen_chk {
        let chk_target = std::path::PathBuf::from(format!("{}.chk", output_path.display()));
        ensure_distinct_io_paths(&[input_path], &[output_path, &chk_target])?;
    } else {
        ensure_distinct_io_paths(&[input_path], &[output_path])?;
    }
    let input_bytes = std::fs::metadata(input_path)
        .map_err(|e| map_io(input_path, e))?
        .len();
    let mut decoder = GzDecoder::new(BufReader::with_capacity(
        IO_BUF_SIZE,
        File::open(input_path).map_err(|e| map_io(input_path, e))?,
    ));
    let mut atomic_out =
        AtomicOutputFile::create(output_path).map_err(|e| map_io(output_path, e))?;
    let writer = atomic_out
        .writer_mut()
        .map_err(|e| map_io(output_path, e))?;
    let mut hasher = Sha256::new();
    let mut emitter = ProgressEmitter::new(input_bytes, on_progress);

    let mut buf = vec![0u8; IO_BUF_SIZE];
    let mut output_bytes: u64 = 0;
    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let n = decoder.read(&mut buf).map_err(|e| map_io(input_path, e))?;
        if n == 0 {
            break;
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| map_io(output_path, e))?;
        hasher.update(&buf[..n]);
        output_bytes += n as u64;
        emitter.maybe_emit(output_bytes.min(input_bytes), 0);
    }
    let staged_out = atomic_out
        .finish_staged()
        .map_err(|e| map_io(output_path, e))?;
    let output_sha256 = format!("{:x}", hasher.finalize());
    let mut tx_files = vec![staged_out];
    let chk_path = if gen_chk {
        let (staged_chk, _) =
            stage_chk_for_staged_file(&tx_files[0], &ChkGenerateOptions::default(), cancel)
                .map_err(|e| InspectError::Io {
                    path: output_path.display().to_string(),
                    source: std::io::Error::other(e.to_string()),
                })?;
        let p = staged_chk.target_path().to_string_lossy().to_string();
        tx_files.push(staged_chk);
        Some(p)
    } else {
        None
    };
    OutputTransaction::commit(&[input_path], tx_files)?;
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(input_bytes);
    emitter.finish(input_bytes, 0);

    Ok(GzipTransformReport {
        input_path: input_path.to_string_lossy().to_string(),
        output_path: output_path.to_string_lossy().to_string(),
        input_bytes,
        output_bytes,
        output_sha256,
        chk_path,
        elapsed_ms,
    })
}

fn sha256_file(path: &Path) -> Result<String, InspectError> {
    let mut reader =
        BufReader::with_capacity(IO_BUF_SIZE, File::open(path).map_err(|e| map_io(path, e))?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; IO_BUF_SIZE];
    loop {
        let n = reader.read(&mut buf).map_err(|e| map_io(path, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn compress_inspect_and_decompress_gzip_roundtrip() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("orders.csv");
        let gz = dir.path().join("orders.csv.gz");
        let restored = dir.path().join("orders_restored.csv");
        std::fs::write(&src, "id,amount\n1,10.00\n2,20.00\n3,30.00,extra\n").unwrap();

        let comp = compress_gzip_with_progress(&src, &gz, true, None, |_| {}).unwrap();
        assert!(comp.chk_path.is_some());

        let report =
            inspect_gzip_with_progress(&gz, &GzipInspectOptions::default(), None, |_| {}).unwrap();
        assert_eq!(report.line_count, 4);
        assert_eq!(report.format_mismatch_lines, 1);
        assert!(!report.healthy);
        assert_eq!(report.compressed_sha256, comp.output_sha256);

        let decomp = decompress_gzip_with_progress(&gz, &restored, false, None, |_| {}).unwrap();
        assert_eq!(decomp.output_sha256, report.uncompressed_sha256);
    }
}
