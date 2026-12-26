use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use encoding_rs::GB18030;

use crate::align::{ByteWidthEncoding, FixedAlignSide, FixedFieldSpec};
use crate::atomic::AtomicOutputFile;
use crate::inspect::{split_delimited_fields, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::json_csv::write_csv_row;
use super::{
    BinFixedConvertOptions, BinFixedConvertReport, BinFixedDirection, HexDumpReport, HexDumpRow,
    IO_BUF_CAPACITY,
};

fn encode_fixed_bytes(
    value: &str,
    spec: &FixedFieldSpec,
    encoding: ByteWidthEncoding,
) -> (Vec<u8>, bool) {
    let pad_byte = if spec.pad_char.is_ascii() {
        spec.pad_char as u8
    } else {
        b' '
    };
    let mut encoded = Vec::with_capacity(spec.width);
    let mut truncated = false;

    for ch in value.chars() {
        let mut utf8_buf = [0u8; 4];
        let ch_str = ch.encode_utf8(&mut utf8_buf);
        let bytes: Vec<u8> = match encoding {
            ByteWidthEncoding::Utf8 => ch_str.as_bytes().to_vec(),
            ByteWidthEncoding::Gbk => GB18030.encode(ch_str).0.into_owned(),
        };
        if encoded.len() + bytes.len() > spec.width {
            truncated = true;
            break;
        }
        encoded.extend_from_slice(&bytes);
    }

    if encoded.len() < spec.width {
        let missing = spec.width - encoded.len();
        match spec.align {
            FixedAlignSide::Left => encoded.resize(spec.width, pad_byte),
            FixedAlignSide::Right => {
                let mut padded = Vec::with_capacity(spec.width);
                padded.resize(missing, pad_byte);
                padded.extend_from_slice(&encoded);
                encoded = padded;
            }
        }
    }
    (encoded, truncated)
}

fn decode_fixed_bytes(bytes: &[u8], encoding: ByteWidthEncoding) -> String {
    match encoding {
        ByteWidthEncoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        ByteWidthEncoding::Gbk => GB18030.decode(bytes).0.into_owned(),
    }
}

/// 无换行符纯定长 `.bin` / `.dat` ↔ 分隔符文本流式互转。
pub fn convert_bin_fixed_with_progress<F>(
    source_path: &Path,
    output_path: &Path,
    options: &BinFixedConvertOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<BinFixedConvertReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    if options.fields.is_empty() || options.fields.iter().any(|f| f.width == 0) {
        return Err(InspectError::InvalidOption(
            "定长字段定义不能为空且每列宽度必须大于 0".to_string(),
        ));
    }

    let started = Instant::now();
    let record_byte_width: usize = options.fields.iter().map(|f| f.width).sum();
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
    ensure_distinct_io_paths(&[source_path], &[output_path])?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut atomic = AtomicOutputFile::create(output_path).map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    let mut emitter = ProgressEmitter::new(total_bytes.max(1), on_progress);

    let mut processed_records: u64 = 0;
    let mut trailing_partial_bytes: usize = 0;
    let mut truncated_fields: u64 = 0;

    {
        let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
            path: output_path.display().to_string(),
            source,
        })?;

        match options.direction {
            BinFixedDirection::BinToDelimited => {
                if options.has_header {
                    let hdr: Vec<String> = options.fields.iter().map(|f| f.name.clone()).collect();
                    write_csv_row(writer, &hdr, options.delimiter, output_path)?;
                }
                let mut rec_buf = vec![0u8; record_byte_width];
                let mut row_vals = Vec::with_capacity(options.fields.len());
                let mut processed_bytes: u64 = 0;

                loop {
                    if is_cancelled(cancel) {
                        return Err(InspectError::Cancelled);
                    }
                    let mut filled = 0usize;
                    while filled < record_byte_width {
                        let n = reader.read(&mut rec_buf[filled..]).map_err(|source| {
                            InspectError::Io {
                                path: source_path.display().to_string(),
                                source,
                            }
                        })?;
                        if n == 0 {
                            break;
                        }
                        filled += n;
                    }
                    if filled == 0 {
                        break;
                    }
                    if filled < record_byte_width {
                        trailing_partial_bytes = filled;
                        break;
                    }
                    processed_bytes += filled as u64;
                    processed_records += 1;

                    row_vals.clear();
                    let mut off = 0usize;
                    for spec in &options.fields {
                        let slice = &rec_buf[off..off + spec.width];
                        off += spec.width;
                        let decoded = decode_fixed_bytes(slice, options.encoding);
                        let cleaned = if options.trim_padding {
                            match spec.align {
                                FixedAlignSide::Left => decoded.trim_end_matches(spec.pad_char),
                                FixedAlignSide::Right => decoded.trim_start_matches(spec.pad_char),
                            }
                        } else {
                            decoded.as_str()
                        };
                        row_vals.push(cleaned.to_string());
                    }
                    write_csv_row(writer, &row_vals, options.delimiter, output_path)?;
                    emitter.maybe_emit(processed_bytes, processed_records);
                }
            }
            BinFixedDirection::DelimitedToBin => {
                let mut raw = Vec::with_capacity(16 * 1024);
                let mut line_no: u64 = 0;
                let mut processed_bytes: u64 = 0;

                loop {
                    if is_cancelled(cancel) {
                        return Err(InspectError::Cancelled);
                    }
                    raw.clear();
                    let n =
                        reader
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
                    if options.has_header && line_no == 1 {
                        continue;
                    }
                    let trimmed = raw.strip_suffix(b"\n").unwrap_or(&raw);
                    let trimmed = trimmed.strip_suffix(b"\r").unwrap_or(trimmed);
                    if trimmed.is_empty() {
                        continue;
                    }
                    let text = match std::str::from_utf8(trimmed) {
                        Ok(s) => std::borrow::Cow::Borrowed(s),
                        Err(_) => {
                            std::borrow::Cow::Owned(decode_fixed_bytes(trimmed, options.encoding))
                        }
                    };
                    let fields =
                        split_delimited_fields(&text, options.delimiter, options.csv_quoted);
                    for (idx, spec) in options.fields.iter().enumerate() {
                        let val = fields.get(idx).map(String::as_str).unwrap_or("");
                        let (encoded, was_trunc) = encode_fixed_bytes(val, spec, options.encoding);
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
                    processed_records += 1;
                    emitter.maybe_emit(processed_bytes, processed_records);
                }
            }
        }
    }

    atomic.commit().map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    emitter.finish(total_bytes, processed_records);

    Ok(BinFixedConvertReport {
        source_path: source_path.display().to_string(),
        output_path: output_path.display().to_string(),
        record_byte_width,
        processed_records,
        trailing_partial_bytes,
        truncated_fields,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn detect_magic_hint(head: &[u8]) -> String {
    if head.starts_with(&[0x1F, 0x8B]) {
        "GZIP 压缩流 (1F 8B)".to_string()
    } else if head.starts_with(b"PK\x03\x04") {
        "ZIP / XLSX 归档 (50 4B 03 04)".to_string()
    } else if head.starts_with(b"PAR1") {
        "Apache Parquet 列存 (50 41 52 31)".to_string()
    } else if head.starts_with(b"%PDF") {
        "PDF 文档 (25 50 44 46)".to_string()
    } else if head.starts_with(&[0xEF, 0xBB, 0xBF]) {
        "UTF-8 含 BOM 文本 (EF BB BF)".to_string()
    } else if head.starts_with(&[0xFF, 0xFE]) {
        "UTF-16 LE 含 BOM 文本 (FF FE)".to_string()
    } else if head.starts_with(&[0xFE, 0xFF]) {
        "UTF-16 BE 含 BOM 文本 (FE FF)".to_string()
    } else if head.iter().take(64).any(|&b| b == 0x00) {
        "二进制数据（含 0x00 空字节）".to_string()
    } else {
        "纯文本或无魔数定长记录流".to_string()
    }
}

/// 十六进制 Hex 预览器：O(1) 偏移寻址，返回魔数识别与 16 字节/行 Hex+ASCII 对照表。
pub fn preview_hex_dump(
    path: &Path,
    start_offset: u64,
    max_bytes: usize,
) -> Result<HexDumpReport, InspectError> {
    let file_size_bytes = fs::metadata(path)
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();
    let mut file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;

    let mut head_buf = [0u8; 64];
    let head_n = file
        .read(&mut head_buf)
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
    let magic_hint = detect_magic_hint(&head_buf[..head_n]);

    let clamped_offset = start_offset.min(file_size_bytes);
    let read_len = max_bytes.clamp(16, 4096);
    file.seek(SeekFrom::Start(clamped_offset))
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
    let mut buf = vec![0u8; read_len];
    let bytes_read = file.read(&mut buf).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    buf.truncate(bytes_read);

    let mut rows = Vec::with_capacity(bytes_read.div_ceil(16));
    for (idx, chunk) in buf.chunks(16).enumerate() {
        let row_offset = clamped_offset + (idx as u64) * 16;
        let hex_bytes = chunk
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        let ascii_preview: String = chunk
            .iter()
            .map(|&b| {
                if (0x20..=0x7E).contains(&b) {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        rows.push(HexDumpRow {
            offset: row_offset,
            offset_hex: format!("{row_offset:08X}"),
            hex_bytes,
            ascii_preview,
        });
    }

    Ok(HexDumpReport {
        path: path.display().to_string(),
        file_size_bytes,
        start_offset: clamped_offset,
        bytes_read,
        magic_hint,
        rows,
    })
}
