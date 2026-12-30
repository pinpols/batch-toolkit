use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use encoding_rs::{Encoding, GB18030, GBK, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::atomic::{AtomicOutputFile, OutputTransaction};
use crate::inspect::InspectError;
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{ProgressEmitter, TaskProgress, is_cancelled};
use crate::sidecar::{ChkGenerateOptions, stage_chk_for_staged_file};
use crate::transform::TargetLineEnding;

const IO_BUF_SIZE: usize = 64 * 1024;
const DETECT_SAMPLE_BYTES: usize = 64 * 1024;

/// 支持的源字符集枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceEncoding {
    Auto,
    Utf8,
    Gb18030,
    Gbk,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodingDetectResult {
    pub detected: String,
    pub has_bom: bool,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscodeOptions {
    pub output_path: String,
    pub source_encoding: SourceEncoding,
    pub target_line_ending: Option<TargetLineEnding>,
    #[serde(default = "default_true")]
    pub strip_utf8_bom: bool,
    #[serde(default)]
    pub generate_chk: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscodeReport {
    pub input_path: String,
    pub output_path: String,
    pub detected_encoding: String,
    pub bytes_read: u64,
    pub bytes_written: u64,
    pub had_malformed_sequences: bool,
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

fn resolve_encoding(enc: SourceEncoding, sample: &[u8]) -> (&'static Encoding, String) {
    match enc {
        SourceEncoding::Utf8 => (UTF_8, "UTF-8".to_string()),
        SourceEncoding::Gb18030 => (GB18030, "GB18030".to_string()),
        SourceEncoding::Gbk => (GBK, "GBK".to_string()),
        SourceEncoding::Utf16Le => (UTF_16LE, "UTF-16LE".to_string()),
        SourceEncoding::Utf16Be => (UTF_16BE, "UTF-16BE".to_string()),
        SourceEncoding::Windows1252 => (WINDOWS_1252, "WINDOWS-1252".to_string()),
        SourceEncoding::Auto => {
            if let Some((bom_enc, _)) = Encoding::for_bom(sample) {
                return (bom_enc, bom_enc.name().to_string());
            }
            let prefix = if sample.len() > 16 {
                &sample[..sample.len().saturating_sub(4)]
            } else {
                sample
            };
            if std::str::from_utf8(prefix).is_ok() {
                (UTF_8, "UTF-8".to_string())
            } else {
                (GB18030, "GB18030".to_string())
            }
        }
    }
}

/// 采样前 64 KiB 快速探测文件字符集。
pub fn detect_encoding(path: &Path) -> Result<EncodingDetectResult, InspectError> {
    let mut file = File::open(path).map_err(|e| map_io(path, e))?;
    let mut buf = vec![0u8; DETECT_SAMPLE_BYTES];
    let n = file.read(&mut buf).map_err(|e| map_io(path, e))?;
    let sample = &buf[..n];

    if let Some((enc, _)) = Encoding::for_bom(sample) {
        return Ok(EncodingDetectResult {
            detected: enc.name().to_string(),
            has_bom: true,
            confidence: "HIGH".to_string(),
        });
    }

    let prefix = if sample.len() > 16 {
        &sample[..sample.len().saturating_sub(4)]
    } else {
        sample
    };
    if std::str::from_utf8(prefix).is_ok() {
        return Ok(EncodingDetectResult {
            detected: "UTF-8".to_string(),
            has_bom: false,
            confidence: "HIGH".to_string(),
        });
    }

    let nul_count = sample.iter().filter(|&&b| b == 0).count();
    if !sample.is_empty() && nul_count * 4 >= sample.len() {
        let even_nuls = sample.iter().step_by(2).filter(|&&b| b == 0).count();
        let odd_nuls = sample
            .iter()
            .skip(1)
            .step_by(2)
            .filter(|&&b| b == 0)
            .count();
        let name = if even_nuls > odd_nuls {
            "UTF-16BE"
        } else {
            "UTF-16LE"
        };
        return Ok(EncodingDetectResult {
            detected: name.to_string(),
            has_bom: false,
            confidence: "MEDIUM".to_string(),
        });
    }

    Ok(EncodingDetectResult {
        detected: "GB18030".to_string(),
        has_bom: false,
        confidence: "MEDIUM".to_string(),
    })
}

/// 恒定低内存流式字符集转码为 UTF-8（可选去 BOM、规范换行符、生成 .chk）。
pub fn transcode_file_with_progress<F>(
    input_path: &Path,
    options: &TranscodeOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<TranscodeReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let out_path = PathBuf::from(&options.output_path);
    if options.generate_chk {
        let chk_target = PathBuf::from(format!("{}.chk", out_path.display()));
        ensure_distinct_io_paths(&[input_path], &[&out_path, &chk_target])?;
    } else {
        ensure_distinct_io_paths(&[input_path], &[&out_path])?;
    }

    let total_bytes = std::fs::metadata(input_path)
        .map_err(|e| map_io(input_path, e))?
        .len();
    let mut sample_file = File::open(input_path).map_err(|e| map_io(input_path, e))?;
    let mut sample = vec![0u8; DETECT_SAMPLE_BYTES.min(total_bytes as usize)];
    let sample_n = sample_file
        .read(&mut sample)
        .map_err(|e| map_io(input_path, e))?;
    let (enc, detected_name) = resolve_encoding(options.source_encoding, &sample[..sample_n]);
    drop(sample_file);

    let mut reader = BufReader::with_capacity(
        IO_BUF_SIZE,
        File::open(input_path).map_err(|e| map_io(input_path, e))?,
    );
    let mut atomic_out = AtomicOutputFile::create(&out_path).map_err(|e| map_io(&out_path, e))?;
    let writer = atomic_out.writer_mut().map_err(|e| map_io(&out_path, e))?;
    let mut hasher = Sha256::new();
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    let mut decoder = if options.strip_utf8_bom {
        enc.new_decoder()
    } else {
        enc.new_decoder_without_bom_handling()
    };

    let mut in_buf = vec![0u8; IO_BUF_SIZE];
    let mut out_str = String::with_capacity(IO_BUF_SIZE * 2);
    let mut bytes_read: u64 = 0;
    let mut bytes_written: u64 = 0;
    let mut had_malformed = false;
    let mut pending_cr = false;

    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let n = reader
            .read(&mut in_buf)
            .map_err(|e| map_io(input_path, e))?;
        let last = n == 0;
        bytes_read += n as u64;

        let mut offset = 0usize;
        loop {
            out_str.clear();
            let (result, read_chunk, malformed) =
                decoder.decode_to_string(&in_buf[offset..n], &mut out_str, last);
            offset += read_chunk;
            if malformed {
                had_malformed = true;
            }
            if !out_str.is_empty() {
                write_normalized(
                    out_str.as_bytes(),
                    options.target_line_ending,
                    &mut pending_cr,
                    writer,
                    &out_path,
                    &mut hasher,
                    &mut bytes_written,
                )?;
            }
            match result {
                encoding_rs::CoderResult::InputEmpty => break,
                encoding_rs::CoderResult::OutputFull => continue,
            }
        }

        emitter.maybe_emit(bytes_read, 0);
        if last {
            break;
        }
    }

    if pending_cr {
        let eol: &[u8] = match options.target_line_ending {
            Some(TargetLineEnding::Lf) => b"\n",
            Some(TargetLineEnding::Crlf) => b"\r\n",
            None => b"\r",
        };
        writer.write_all(eol).map_err(|e| map_io(&out_path, e))?;
        hasher.update(eol);
        bytes_written += eol.len() as u64;
    }

    let staged_out = atomic_out
        .finish_staged()
        .map_err(|e| map_io(&out_path, e))?;
    let output_sha256 = format!("{:x}", hasher.finalize());
    let mut tx_files = vec![staged_out];
    let chk_path = if options.generate_chk {
        let (staged_chk, _) =
            stage_chk_for_staged_file(&tx_files[0], &ChkGenerateOptions::default(), cancel)
                .map_err(|e| InspectError::Io {
                    path: out_path.display().to_string(),
                    source: std::io::Error::other(e.to_string()),
                })?;
        let p = staged_chk.target_path().to_string_lossy().to_string();
        tx_files.push(staged_chk);
        Some(p)
    } else {
        None
    };
    OutputTransaction::commit(&[input_path], tx_files)?;
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);
    emitter.finish(bytes_read, 0);

    Ok(TranscodeReport {
        input_path: input_path.to_string_lossy().to_string(),
        output_path: options.output_path.clone(),
        detected_encoding: detected_name,
        bytes_read,
        bytes_written,
        had_malformed_sequences: had_malformed,
        output_sha256,
        chk_path,
        elapsed_ms,
    })
}

fn write_normalized(
    bytes: &[u8],
    target_eol: Option<TargetLineEnding>,
    pending_cr: &mut bool,
    writer: &mut BufWriter<File>,
    out_path: &Path,
    hasher: &mut Sha256,
    bytes_written: &mut u64,
) -> Result<(), InspectError> {
    let Some(target) = target_eol else {
        writer.write_all(bytes).map_err(|e| map_io(out_path, e))?;
        hasher.update(bytes);
        *bytes_written += bytes.len() as u64;
        return Ok(());
    };

    let eol: &[u8] = match target {
        TargetLineEnding::Lf => b"\n",
        TargetLineEnding::Crlf => b"\r\n",
    };

    let mut out = Vec::with_capacity(bytes.len() + 64);
    for &b in bytes {
        if *pending_cr {
            *pending_cr = false;
            if b == b'\n' {
                out.extend_from_slice(eol);
                continue;
            }
            out.extend_from_slice(eol);
        }
        if b == b'\r' {
            *pending_cr = true;
        } else if b == b'\n' {
            out.extend_from_slice(eol);
        } else {
            out.push(b);
        }
    }
    writer.write_all(&out).map_err(|e| map_io(out_path, e))?;
    hasher.update(&out);
    *bytes_written += out.len() as u64;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn transcodes_gb18030_to_utf8_lf() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("legacy_gbk.csv");
        let dst = dir.path().join("utf8.csv");

        let (encoded, _, _) =
            GB18030.encode("编号,姓名,金额\r\n1,张三,100.50\r\n2,李四,200.00\r\n");
        std::fs::write(&src, encoded).unwrap();

        let detected = detect_encoding(&src).unwrap();
        assert_eq!(detected.detected, "GB18030");

        let report = transcode_file_with_progress(
            &src,
            &TranscodeOptions {
                output_path: dst.to_string_lossy().to_string(),
                source_encoding: SourceEncoding::Auto,
                target_line_ending: Some(TargetLineEnding::Lf),
                strip_utf8_bom: true,
                generate_chk: true,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.detected_encoding, "GB18030");
        assert!(!report.had_malformed_sequences);
        assert!(report.chk_path.is_some());
        let content = std::fs::read_to_string(&dst).unwrap();
        assert_eq!(content, "编号,姓名,金额\n1,张三,100.50\n2,李四,200.00\n");
    }
}
