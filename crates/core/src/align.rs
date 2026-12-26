//! 批处理文件结构对齐与按列分组拆分流式引擎（O(单行) 常驻内存）：
//! 1. 分隔符文件列数自动对齐修复（缺列补齐 / 多列截断或合并末列）
//! 2. 定长文件按字段宽度逐列检测、补齐/截断（支持 UTF-8 与 GBK/GB18030 精确字节宽，不切碎多字节字符）
//! 3. 定长 ↔ 分隔符流式互转
//! 4. 按指定列值流式分组拆分（带句柄上限 LRU 池，防大基数分组耗尽文件描述符）

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use encoding_rs::GB18030;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::atomic::AtomicOutputFile;
use crate::inspect::{split_delimited_fields, write_delimited_field, InspectError, LineIssue};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

const IO_BUF_CAPACITY: usize = 256 * 1024;
const DEFAULT_MAX_OPEN_WRITERS: usize = 64;

/// 多列处理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OverflowPolicy {
    /// 截断超出目标列数的尾部列。
    Truncate,
    /// 将多余列用分隔符拼回最后一列，保留完整数据。
    MergeLast,
}

/// 分隔符列数对齐配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelimitedAlignOptions {
    pub delimiter: char,
    pub expected_columns: usize,
    #[serde(default)]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub keep_header: bool,
    /// 缺列时的填充值，默认为空字符串（即仅补分隔符）。
    #[serde(default)]
    pub pad_value: String,
    #[serde(default = "default_overflow_policy")]
    pub overflow_policy: OverflowPolicy,
}

fn default_true() -> bool {
    true
}

fn default_overflow_policy() -> OverflowPolicy {
    OverflowPolicy::MergeLast
}

/// 分隔符列数对齐报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelimitedAlignReport {
    pub source_path: String,
    pub output_path: String,
    pub total_lines: u64,
    pub unchanged_lines: u64,
    pub padded_lines: u64,
    pub overflow_fixed_lines: u64,
    pub invalid_utf8_lines: u64,
    pub elapsed_ms: u64,
}

/// 定长字段字节宽计算编码。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ByteWidthEncoding {
    /// UTF-8 字节宽（中文 3 字节，ASCII 1 字节）。
    #[default]
    Utf8,
    /// GBK / GB18030 字节宽（中文 2 字节，ASCII 1 字节，银行/核心批处理主流）。
    Gbk,
}

/// 定长字段对齐方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FixedAlignSide {
    /// 左对齐（右侧补齐填充字符，常用于文本/账号）。
    #[default]
    Left,
    /// 右对齐（左侧补齐填充字符，常用于金额/序号补零）。
    Right,
}

/// 单个定长字段规格。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedFieldSpec {
    pub name: String,
    /// 字段目标字节宽度（必须 > 0）。
    pub width: usize,
    #[serde(default)]
    pub align: FixedAlignSide,
    /// 填充单字节 ASCII 字符（默认空格 `' '`；金额字段常用 `'0'`）。
    #[serde(default = "default_pad_char")]
    pub pad_char: char,
}

fn default_pad_char() -> char {
    ' '
}

/// 定长文件检测与对齐配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedWidthOptions {
    pub fields: Vec<FixedFieldSpec>,
    #[serde(default)]
    pub encoding: ByteWidthEncoding,
    #[serde(default)]
    pub truncate_overflow: bool,
    #[serde(default = "default_max_issues")]
    pub max_issues: usize,
}

fn default_max_issues() -> usize {
    50
}

/// 定长文件检测/对齐报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedWidthReport {
    pub source_path: String,
    pub output_path: Option<String>,
    pub expected_line_bytes: usize,
    pub total_lines: u64,
    pub valid_lines: u64,
    pub short_lines: u64,
    pub long_lines: u64,
    pub fixed_lines: u64,
    pub issues: Vec<LineIssue>,
    pub elapsed_ms: u64,
}

/// 定长 ↔ 分隔符互转方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FixedConvertDirection {
    /// 定长 → 分隔符（逐列按字节宽切分并去除填充）。
    FixedToDelimited,
    /// 分隔符 → 定长（逐列按字段定义补齐/截断）。
    DelimitedToFixed,
}

/// 定长与分隔符互转配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedConvertOptions {
    pub direction: FixedConvertDirection,
    pub fields: Vec<FixedFieldSpec>,
    pub delimiter: char,
    #[serde(default)]
    pub encoding: ByteWidthEncoding,
    #[serde(default)]
    pub csv_quoted: bool,
    /// FixedToDelimited 时是否首行输出字段名表头；DelimitedToFixed 时是否跳过源表头。
    #[serde(default)]
    pub has_header: bool,
    #[serde(default = "default_true")]
    pub trim_padding: bool,
}

/// 定长与分隔符互转报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedConvertReport {
    pub source_path: String,
    pub output_path: String,
    pub processed_lines: u64,
    pub truncated_fields: u64,
    pub elapsed_ms: u64,
}

/// 按列值分组拆分配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSplitOptions {
    pub delimiter: char,
    /// 1-based 分组列序号。
    pub column_index: usize,
    #[serde(default)]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    /// 输出文件名前缀（如 `split_`）。
    #[serde(default = "default_split_prefix")]
    pub file_prefix: String,
    /// 最大同时打开的文件句柄数（默认 64）。
    #[serde(default = "default_max_writers")]
    pub max_open_files: usize,
}

fn default_split_prefix() -> String {
    "part_".to_string()
}

fn default_max_writers() -> usize {
    DEFAULT_MAX_OPEN_WRITERS
}

/// 单个按列分组产出文件信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSplitGroup {
    pub key: String,
    pub path: String,
    pub lines: u64,
}

/// 按列值分组拆分报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSplitReport {
    pub source_path: String,
    pub output_dir: String,
    pub total_data_lines: u64,
    pub group_count: usize,
    pub groups: Vec<ColumnSplitGroup>,
    pub elapsed_ms: u64,
}

fn trim_line_ending(raw: &[u8]) -> &[u8] {
    let mut end = raw.len();
    if end > 0 && raw[end - 1] == b'\n' {
        end -= 1;
    }
    if end > 0 && raw[end - 1] == b'\r' {
        end -= 1;
    }
    &raw[..end]
}

fn pad_byte_of(spec: &FixedFieldSpec) -> u8 {
    if spec.pad_char.is_ascii() {
        spec.pad_char as u8
    } else {
        b' '
    }
}

/// 按指定编码计算字符切片并安全截断到不超过 `max_bytes`，绝不切碎多字节字符。
fn encode_and_fit_field(
    value: &str,
    spec: &FixedFieldSpec,
    encoding: ByteWidthEncoding,
) -> (Vec<u8>, bool) {
    let pad_byte = pad_byte_of(spec);
    let mut encoded = Vec::with_capacity(spec.width);
    let mut truncated = false;

    for ch in value.chars() {
        let mut utf8_buf = [0u8; 4];
        let ch_str = ch.encode_utf8(&mut utf8_buf);
        let bytes: Vec<u8> = match encoding {
            ByteWidthEncoding::Utf8 => ch_str.as_bytes().to_vec(),
            ByteWidthEncoding::Gbk => {
                let (cow, _, _) = GB18030.encode(ch_str);
                cow.into_owned()
            }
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
            FixedAlignSide::Left => {
                encoded.resize(spec.width, pad_byte);
            }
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

fn decode_bytes_for_encoding(bytes: &[u8], encoding: ByteWidthEncoding) -> String {
    match encoding {
        ByteWidthEncoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        ByteWidthEncoding::Gbk => {
            let (cow, _, _) = GB18030.decode(bytes);
            cow.into_owned()
        }
    }
}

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

/// 将原始业务分组值转换为安全且永不碰撞的文件名片段：
/// - 纯 ASCII 字母数字且长度 <= 40 直接使用；
/// - 含中文、特殊字符或超长值时附加原始值的 8 位 SHA-256 摘要，彻底杜绝「北京」「上海」碰撞。
fn build_collision_free_stem(raw_key: &str) -> String {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return "_EMPTY_".to_string();
    }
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
    let mut writers: HashMap<String, BufWriter<File>> = HashMap::new();
    let mut lru: VecDeque<String> = VecDeque::new();
    let mut group_meta: HashMap<String, (PathBuf, u64)> = HashMap::new();

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut line_no: u64 = 0;
    let mut total_data_lines: u64 = 0;
    let mut processed_bytes: u64 = 0;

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
            "_EMPTY_".to_string()
        } else {
            raw_key.to_string()
        };

        let is_new_group = !group_meta.contains_key(&group_key);
        let target_path = if let Some((existing_path, _)) = group_meta.get(&group_key) {
            existing_path.clone()
        } else {
            let safe_stem = build_collision_free_stem(&group_key);
            let p = output_dir.join(format!("{}{}.{}", options.file_prefix, safe_stem, ext));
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
            key,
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn aligns_delimited_short_and_overflow_rows() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("raw.csv");
        let out = dir.path().join("aligned.csv");
        fs::write(&src, "a,b,c\n1,2\n1,2,3\n1,2,3,4,5\n").unwrap();

        let report = align_delimited_file_with_progress(
            &src,
            &out,
            &DelimitedAlignOptions {
                delimiter: ',',
                expected_columns: 3,
                csv_quoted: true,
                keep_header: true,
                pad_value: String::new(),
                overflow_policy: OverflowPolicy::MergeLast,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_lines, 4);
        assert_eq!(report.padded_lines, 1);
        assert_eq!(report.overflow_fixed_lines, 1);
        let result = fs::read_to_string(&out).unwrap();
        assert_eq!(result, "a,b,c\n1,2,\n1,2,3\n1,2,\"3,4,5\"\n");
    }

    #[test]
    fn converts_fixed_width_with_gbk_byte_widths() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("delim.txt");
        let fixed = dir.path().join("fixed.dat");
        let back = dir.path().join("back.csv");
        fs::write(&src, "张三|120\n李四王五|9\n").unwrap();

        let fields = vec![
            FixedFieldSpec {
                name: "name".to_string(),
                width: 6, // GBK 最多 3 个汉字（6 字节）
                align: FixedAlignSide::Left,
                pad_char: ' ',
            },
            FixedFieldSpec {
                name: "amt".to_string(),
                width: 6,
                align: FixedAlignSide::Right,
                pad_char: '0',
            },
        ];

        let r1 = convert_fixed_delimited_with_progress(
            &src,
            &fixed,
            &FixedConvertOptions {
                direction: FixedConvertDirection::DelimitedToFixed,
                fields: fields.clone(),
                delimiter: '|',
                encoding: ByteWidthEncoding::Gbk,
                csv_quoted: false,
                has_header: false,
                trim_padding: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r1.processed_lines, 2);
        assert_eq!(r1.truncated_fields, 1); // 李四王五(8B) -> 李四王(6B)

        // 检测定长字节宽度（每行严格 12 字节）
        let check = check_or_align_fixed_width_with_progress(
            &fixed,
            None,
            &FixedWidthOptions {
                fields: fields.clone(),
                encoding: ByteWidthEncoding::Gbk,
                truncate_overflow: false,
                max_issues: 10,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(check.expected_line_bytes, 12);
        assert_eq!(check.valid_lines, 2);
        assert_eq!(check.short_lines, 0);

        // 转回分隔符
        convert_fixed_delimited_with_progress(
            &fixed,
            &back,
            &FixedConvertOptions {
                direction: FixedConvertDirection::FixedToDelimited,
                fields,
                delimiter: ',',
                encoding: ByteWidthEncoding::Gbk,
                csv_quoted: false,
                has_header: true,
                trim_padding: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&back).unwrap(),
            "name,amt\n张三,120\n李四王,9\n"
        );
    }

    #[test]
    fn splits_file_by_column_preserving_header() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("orders.csv");
        let out_dir = dir.path().join("groups");
        fs::write(&src, "org,id\nBJ,1\nSH,2\nBJ,3\n").unwrap();

        let report = split_by_column_with_progress(
            &src,
            &out_dir,
            &ColumnSplitOptions {
                delimiter: ',',
                column_index: 1,
                csv_quoted: false,
                has_header: true,
                file_prefix: "org_".to_string(),
                max_open_files: 4,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.group_count, 2);
        assert_eq!(report.total_data_lines, 3);
        assert_eq!(
            fs::read_to_string(out_dir.join("org_BJ.csv")).unwrap(),
            "org,id\nBJ,1\nBJ,3\n"
        );
    }

    #[test]
    fn splits_chinese_column_values_without_collision() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("cities.csv");
        let out_dir = dir.path().join("by_city");
        fs::write(&src, "id,city\n1,北京\n2,上海\n3,北京\n").unwrap();

        let report = split_by_column_with_progress(
            &src,
            &out_dir,
            &ColumnSplitOptions {
                delimiter: ',',
                column_index: 2,
                csv_quoted: false,
                has_header: true,
                file_prefix: "part_".to_string(),
                max_open_files: 8,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.group_count, 2);
        let bj = report.groups.iter().find(|g| g.key == "北京").unwrap();
        let sh = report.groups.iter().find(|g| g.key == "上海").unwrap();
        assert_ne!(bj.path, sh.path);
        assert_eq!(bj.lines, 2);
        assert_eq!(sh.lines, 1);
        assert_eq!(
            fs::read_to_string(&bj.path).unwrap(),
            "id,city\n1,北京\n3,北京\n"
        );
        assert_eq!(fs::read_to_string(&sh.path).unwrap(), "id,city\n2,上海\n");
    }
}
