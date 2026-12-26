use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crate::atomic::AtomicOutputFile;
use crate::inspect::{split_delimited_fields, write_delimited_field, InspectError, LineIssue};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::{
    decode_bytes_for_encoding, encode_and_fit_field, pad_byte_of, trim_line_ending, FixedAlignSide,
    FixedConvertDirection, FixedConvertOptions, FixedConvertReport, FixedFieldSpec,
    FixedWidthOptions, FixedWidthReport, IO_BUF_CAPACITY,
};

/// 定长文件按字段总字节宽检测；若提供 `output_path`，同时执行流式对齐补齐/安全截断。
pub fn check_or_align_fixed_width_with_progress<F>(
    source_path: &Path,
    output_path: Option<&Path>,
    options: &FixedWidthOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<FixedWidthReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    if options.fields.is_empty() || options.fields.iter().any(|f| f.width == 0) {
        return Err(InspectError::InvalidOption(
            "定长字段定义不能为空且每列宽度必须大于 0".to_string(),
        ));
    }
    if let Some(out) = output_path {
        ensure_distinct_io_paths(&[source_path], &[out])?;
    }

    let started = Instant::now();
    let expected_line_bytes: usize = options.fields.iter().map(|f| f.width).sum();
    let total_bytes = fs::metadata(source_path)
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?
        .len();

    let file = File::open(source_path).map_err(|source| InspectError::Io {
        path: source_path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    let mut atomic = match output_path {
        Some(out) => Some(
            AtomicOutputFile::create(out).map_err(|source| InspectError::Io {
                path: out.display().to_string(),
                source,
            })?,
        ),
        None => None,
    };

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut total_lines: u64 = 0;
    let mut valid_lines: u64 = 0;
    let mut short_lines: u64 = 0;
    let mut long_lines: u64 = 0;
    let mut fixed_lines: u64 = 0;
    let mut issues = Vec::new();
    let mut processed_bytes: u64 = 0;

    let last_pad = options.fields.last().map(pad_byte_of).unwrap_or(b' ');

    loop {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        raw.clear();
        let n = reader
            .read_until(b'\n', &mut raw)
            .map_err(|source| InspectError::Io {
                path: source_path.display().to_string(),
                source,
            })?;
        if n == 0 {
            break;
        }
        processed_bytes += n as u64;
        total_lines += 1;

        let content = trim_line_ending(&raw);
        let len = content.len();
        if len == expected_line_bytes {
            valid_lines += 1;
            if let Some(ref mut a) = atomic {
                let w = a.writer_mut().map_err(|source| InspectError::Io {
                    path: output_path
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    source,
                })?;
                w.write_all(content)
                    .and_then(|()| w.write_all(b"\n"))
                    .map_err(|source| InspectError::Io {
                        path: output_path
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                        source,
                    })?;
            }
        } else {
            if len < expected_line_bytes {
                short_lines += 1;
            } else {
                long_lines += 1;
            }
            if issues.len() < options.max_issues {
                issues.push(LineIssue {
                    line_number: total_lines,
                    kind: if len < expected_line_bytes {
                        "FIXED_WIDTH_SHORT".to_string()
                    } else {
                        "FIXED_WIDTH_LONG".to_string()
                    },
                    detail: format!(
                        "实际字节宽 {} 与期望总宽 {} 不一致",
                        len, expected_line_bytes
                    ),
                });
            }

            if let Some(ref mut a) = atomic {
                let out_line = if len < expected_line_bytes {
                    fixed_lines += 1;
                    let mut buf = Vec::with_capacity(expected_line_bytes);
                    buf.extend_from_slice(content);
                    buf.resize(expected_line_bytes, last_pad);
                    buf
                } else if options.truncate_overflow {
                    fixed_lines += 1;
                    // 安全截断：解码后按字节预算重新编码，避免切碎中文多字节
                    let text = decode_bytes_for_encoding(content, options.encoding);
                    let synthetic = FixedFieldSpec {
                        name: "_line".to_string(),
                        width: expected_line_bytes,
                        align: FixedAlignSide::Left,
                        pad_char: last_pad as char,
                    };
                    encode_and_fit_field(&text, &synthetic, options.encoding).0
                } else {
                    content.to_vec()
                };
                let w = a.writer_mut().map_err(|source| InspectError::Io {
                    path: output_path
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    source,
                })?;
                w.write_all(&out_line)
                    .and_then(|()| w.write_all(b"\n"))
                    .map_err(|source| InspectError::Io {
                        path: output_path
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                        source,
                    })?;
            }
        }

        emitter.maybe_emit(processed_bytes, total_lines);
    }

    if let Some(a) = atomic {
        a.commit().map_err(|source| InspectError::Io {
            path: output_path
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            source,
        })?;
    }

    emitter.finish(total_bytes, total_lines);

    Ok(FixedWidthReport {
        source_path: source_path.display().to_string(),
        output_path: output_path.map(|p| p.display().to_string()),
        expected_line_bytes,
        total_lines,
        valid_lines,
        short_lines,
        long_lines,
        fixed_lines,
        issues,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// 流式定长 ↔ 分隔符互转。
pub fn convert_fixed_delimited_with_progress<F>(
    source_path: &Path,
    output_path: &Path,
    options: &FixedConvertOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<FixedConvertReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    if options.fields.is_empty() || options.fields.iter().any(|f| f.width == 0) {
        return Err(InspectError::InvalidOption(
            "字段宽度定义不能为空且每列宽度必须大于 0".to_string(),
        ));
    }
    ensure_distinct_io_paths(&[source_path], &[output_path])?;

    let started = Instant::now();
    let total_bytes = fs::metadata(source_path)
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?
        .len();

    let file = File::open(source_path).map_err(|source| InspectError::Io {
        path: source_path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut atomic = AtomicOutputFile::create(output_path).map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);

    let mut delim_buf = [0u8; 4];
    let delim_bytes = options.delimiter.encode_utf8(&mut delim_buf).as_bytes();

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut line_no: u64 = 0;
    let mut processed_lines: u64 = 0;
    let mut truncated_fields: u64 = 0;
    let mut processed_bytes: u64 = 0;

    {
        let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
            path: output_path.display().to_string(),
            source,
        })?;

        if options.direction == FixedConvertDirection::FixedToDelimited && options.has_header {
            for (idx, spec) in options.fields.iter().enumerate() {
                if idx > 0 {
                    writer
                        .write_all(delim_bytes)
                        .map_err(|source| InspectError::Io {
                            path: output_path.display().to_string(),
                            source,
                        })?;
                }
                write_delimited_field(writer, &spec.name, options.delimiter).map_err(|source| {
                    InspectError::Io {
                        path: output_path.display().to_string(),
                        source,
                    }
                })?;
            }
            writer.write_all(b"\n").map_err(|source| InspectError::Io {
                path: output_path.display().to_string(),
                source,
            })?;
        }

        loop {
            if is_cancelled(cancel) {
                return Err(InspectError::Cancelled);
            }
            raw.clear();
            let n = reader
                .read_until(b'\n', &mut raw)
                .map_err(|source| InspectError::Io {
                    path: source_path.display().to_string(),
                    source,
                })?;
            if n == 0 {
                break;
            }
            processed_bytes += n as u64;
            line_no += 1;

            let content = trim_line_ending(&raw);
            if options.direction == FixedConvertDirection::DelimitedToFixed
                && options.has_header
                && line_no == 1
            {
                continue;
            }

            processed_lines += 1;
            match options.direction {
                FixedConvertDirection::FixedToDelimited => {
                    let mut offset = 0usize;
                    for (idx, spec) in options.fields.iter().enumerate() {
                        if idx > 0 {
                            writer
                                .write_all(delim_bytes)
                                .map_err(|source| InspectError::Io {
                                    path: output_path.display().to_string(),
                                    source,
                                })?;
                        }
                        let slice = if offset >= content.len() {
                            &[][..]
                        } else {
                            let end = (offset + spec.width).min(content.len());
                            &content[offset..end]
                        };
                        offset += spec.width;

                        let decoded = decode_bytes_for_encoding(slice, options.encoding);
                        let cleaned = if options.trim_padding {
                            match spec.align {
                                FixedAlignSide::Left => decoded.trim_end_matches(spec.pad_char),
                                FixedAlignSide::Right => decoded.trim_start_matches(spec.pad_char),
                            }
                        } else {
                            decoded.as_str()
                        };
                        write_delimited_field(writer, cleaned, options.delimiter).map_err(
                            |source| InspectError::Io {
                                path: output_path.display().to_string(),
                                source,
                            },
                        )?;
                    }
                    writer.write_all(b"\n").map_err(|source| InspectError::Io {
                        path: output_path.display().to_string(),
                        source,
                    })?;
                }
                FixedConvertDirection::DelimitedToFixed => {
                    // 源文件若本身为合法 UTF-8 则优先按 UTF-8 解析，再按目标编码编码输出定长字节
                    let text = match std::str::from_utf8(content) {
                        Ok(s) => std::borrow::Cow::Borrowed(s),
                        Err(_) => std::borrow::Cow::Owned(decode_bytes_for_encoding(
                            content,
                            options.encoding,
                        )),
                    };
                    let fields =
                        split_delimited_fields(&text, options.delimiter, options.csv_quoted);
                    for (idx, spec) in options.fields.iter().enumerate() {
                        let val = fields.get(idx).map(String::as_str).unwrap_or("");
                        let (encoded, was_trunc) =
                            encode_and_fit_field(val, spec, options.encoding);
                        if was_trunc {
                            truncated_fields += 1;
                        }
                        writer
                            .write_all(&encoded)
                            .map_err(|source| InspectError::Io {
                                path: output_path.display().to_string(),
                                source,
                            })?;
                    }
                    writer.write_all(b"\n").map_err(|source| InspectError::Io {
                        path: output_path.display().to_string(),
                        source,
                    })?;
                }
            }

            emitter.maybe_emit(processed_bytes, processed_lines);
        }
    }

    atomic.commit().map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    emitter.finish(total_bytes, processed_lines);

    Ok(FixedConvertReport {
        source_path: source_path.display().to_string(),
        output_path: output_path.display().to_string(),
        processed_lines,
        truncated_fields,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}
