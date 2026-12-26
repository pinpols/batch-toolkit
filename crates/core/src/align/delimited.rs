use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crate::atomic::AtomicOutputFile;
use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{split_delimited_fields, write_delimited_field, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::{
    trim_line_ending, DelimitedAlignOptions, DelimitedAlignReport, OverflowPolicy, IO_BUF_CAPACITY,
};

/// 流式分隔符列数对齐修复：缺列补空分隔符/填充值，多列按策略截断或合并末列。
pub fn align_delimited_file_with_progress<F>(
    source_path: &Path,
    output_path: &Path,
    options: &DelimitedAlignOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<DelimitedAlignReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    if options.expected_columns == 0 {
        return Err(InspectError::InvalidOption(
            "expected_columns 必须大于 0".to_string(),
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

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut total_lines: u64 = 0;
    let mut unchanged_lines: u64 = 0;
    let mut padded_lines: u64 = 0;
    let mut overflow_fixed_lines: u64 = 0;
    let mut invalid_utf8_lines: u64 = 0;
    let mut processed_bytes: u64 = 0;

    let mut delim_buf = [0u8; 4];
    let delim_bytes = options.delimiter.encode_utf8(&mut delim_buf).as_bytes();

    {
        let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
            path: output_path.display().to_string(),
            source,
        })?;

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
            total_lines += 1;

            let content = trim_line_ending(&raw);
            if total_lines == 1 && options.keep_header {
                writer
                    .write_all(content)
                    .and_then(|()| writer.write_all(b"\n"))
                    .map_err(|source| InspectError::Io {
                        path: output_path.display().to_string(),
                        source,
                    })?;
                unchanged_lines += 1;
                continue;
            }

            let Ok(text) = std::str::from_utf8(content) else {
                invalid_utf8_lines += 1;
                writer
                    .write_all(content)
                    .and_then(|()| writer.write_all(b"\n"))
                    .map_err(|source| InspectError::Io {
                        path: output_path.display().to_string(),
                        source,
                    })?;
                continue;
            };

            let fields = split_delimited_fields(text, options.delimiter, options.csv_quoted);
            if fields.len() == options.expected_columns {
                unchanged_lines += 1;
                writer
                    .write_all(content)
                    .and_then(|()| writer.write_all(b"\n"))
                    .map_err(|source| InspectError::Io {
                        path: output_path.display().to_string(),
                        source,
                    })?;
            } else if fields.len() < options.expected_columns {
                padded_lines += 1;
                for (idx, field) in fields.iter().enumerate() {
                    if idx > 0 {
                        writer
                            .write_all(delim_bytes)
                            .map_err(|source| InspectError::Io {
                                path: output_path.display().to_string(),
                                source,
                            })?;
                    }
                    write_delimited_field(writer, field, options.delimiter).map_err(|source| {
                        InspectError::Io {
                            path: output_path.display().to_string(),
                            source,
                        }
                    })?;
                }
                for idx in fields.len()..options.expected_columns {
                    if idx > 0 {
                        writer
                            .write_all(delim_bytes)
                            .map_err(|source| InspectError::Io {
                                path: output_path.display().to_string(),
                                source,
                            })?;
                    }
                    write_delimited_field(writer, &options.pad_value, options.delimiter).map_err(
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
            } else {
                overflow_fixed_lines += 1;
                let last_idx = options.expected_columns - 1;
                for (idx, field) in fields.iter().take(last_idx).enumerate() {
                    if idx > 0 {
                        writer
                            .write_all(delim_bytes)
                            .map_err(|source| InspectError::Io {
                                path: output_path.display().to_string(),
                                source,
                            })?;
                    }
                    write_delimited_field(writer, field, options.delimiter).map_err(|source| {
                        InspectError::Io {
                            path: output_path.display().to_string(),
                            source,
                        }
                    })?;
                }
                if last_idx > 0 {
                    writer
                        .write_all(delim_bytes)
                        .map_err(|source| InspectError::Io {
                            path: output_path.display().to_string(),
                            source,
                        })?;
                }
                match options.overflow_policy {
                    OverflowPolicy::Truncate => {
                        if let Some(last) = fields.get(last_idx) {
                            write_delimited_field(writer, last, options.delimiter).map_err(
                                |source| InspectError::Io {
                                    path: output_path.display().to_string(),
                                    source,
                                },
                            )?;
                        }
                    }
                    OverflowPolicy::MergeLast => {
                        let merged = fields[last_idx..].join(&options.delimiter.to_string());
                        write_delimited_field(writer, &merged, options.delimiter).map_err(
                            |source| InspectError::Io {
                                path: output_path.display().to_string(),
                                source,
                            },
                        )?;
                    }
                }
                writer.write_all(b"\n").map_err(|source| InspectError::Io {
                    path: output_path.display().to_string(),
                    source,
                })?;
            }

            emitter.maybe_emit(processed_bytes, total_lines);
        }
    }

    atomic.commit().map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    emitter.finish(total_bytes, total_lines);

    Ok(DelimitedAlignReport {
        source_path: source_path.display().to_string(),
        output_path: output_path.display().to_string(),
        total_lines,
        unchanged_lines,
        padded_lines,
        overflow_fixed_lines,
        invalid_utf8_lines,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}
