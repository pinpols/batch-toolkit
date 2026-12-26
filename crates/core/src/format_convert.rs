//! 格式流式互转与二进制十六进制预览引擎（O(单行/单记录) 恒定内存）：
//! 1. JSONL / JSON 数组 → CSV（支持嵌套对象点号扁平化 `a.b` 与自动列头推断）
//! 2. CSV / 分隔符 → JSONL / JSON 数组（支持首行表头映射与可选数值/布尔类型推断）
//! 3. 无换行符纯定长 `.bin` / `.dat` ↔ 分隔符互转（支持 UTF-8 与 GBK/GB18030 精确字节宽）
//! 4. 十六进制 Hex 预览器（O(1) 偏移寻址 + 文件魔数识别 + 16 字节/行 Hex/ASCII 对照）

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use encoding_rs::GB18030;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::align::{ByteWidthEncoding, FixedAlignSide, FixedFieldSpec};
use crate::atomic::AtomicOutputFile;
use crate::inspect::{split_delimited_fields, write_delimited_field, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

const IO_BUF_CAPACITY: usize = 256 * 1024;

/// JSON / JSONL → CSV 转换配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonToCsvOptions {
    #[serde(default = "default_comma")]
    pub delimiter: char,
    /// 可选：指定输出列顺序；留空时自动扫描前 `infer_rows` 条记录汇总列头。
    #[serde(default)]
    pub columns: Vec<String>,
    /// 自动推断列头时的采样记录数（默认 2000）。
    #[serde(default = "default_infer_rows")]
    pub infer_rows: usize,
    #[serde(default = "default_true")]
    pub flatten_nested: bool,
    #[serde(default = "default_true")]
    pub write_header: bool,
}

fn default_comma() -> char {
    ','
}
fn default_infer_rows() -> usize {
    2000
}
fn default_true() -> bool {
    true
}

/// JSON / JSONL → CSV 转换报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonToCsvReport {
    pub source_path: String,
    pub output_path: String,
    pub detected_format: String,
    pub columns: Vec<String>,
    pub written_rows: u64,
    pub skipped_lines: u64,
    pub elapsed_ms: u64,
}

/// CSV / 分隔符 → JSONL / JSON 数组转换配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvToJsonOptions {
    #[serde(default = "default_comma")]
    pub delimiter: char,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    /// true 输出 JSON 数组 `[...]`，false 输出每行一个对象的 JSONL（大文件推荐）。
    #[serde(default)]
    pub output_array: bool,
    /// 是否将数字/布尔/空值自动转为对应 JSON 原生类型。
    #[serde(default = "default_true")]
    pub infer_types: bool,
}

/// CSV → JSON 转换报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvToJsonReport {
    pub source_path: String,
    pub output_path: String,
    pub output_format: String,
    pub written_records: u64,
    pub elapsed_ms: u64,
}

/// 无换行纯定长 `.bin` / `.dat` 互转方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BinFixedDirection {
    /// 无换行定长 `.bin` → 分隔符文本
    BinToDelimited,
    /// 分隔符文本 → 无换行定长 `.bin`
    DelimitedToBin,
}

/// 无换行纯定长 `.bin` 互转配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BinFixedConvertOptions {
    pub direction: BinFixedDirection,
    pub fields: Vec<FixedFieldSpec>,
    #[serde(default = "default_comma")]
    pub delimiter: char,
    #[serde(default)]
    pub encoding: ByteWidthEncoding,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default)]
    pub has_header: bool,
    #[serde(default = "default_true")]
    pub trim_padding: bool,
}

/// 无换行纯定长 `.bin` 互转报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BinFixedConvertReport {
    pub source_path: String,
    pub output_path: String,
    pub record_byte_width: usize,
    pub processed_records: u64,
    pub trailing_partial_bytes: usize,
    pub truncated_fields: u64,
    pub elapsed_ms: u64,
}

/// 十六进制预览单行（每行 16 字节）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexDumpRow {
    pub offset: u64,
    pub offset_hex: String,
    pub hex_bytes: String,
    pub ascii_preview: String,
}

/// 十六进制 Hex 预览报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexDumpReport {
    pub path: String,
    pub file_size_bytes: u64,
    pub start_offset: u64,
    pub bytes_read: usize,
    pub magic_hint: String,
    pub rows: Vec<HexDumpRow>,
}

fn flatten_value(prefix: &str, val: &Value, flatten: bool, out: &mut BTreeMap<String, String>) {
    match val {
        Value::Object(map) if flatten => {
            for (k, v) in map {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_value(&key, v, flatten, out);
            }
        }
        Value::Null => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string(), String::new());
            }
        }
        Value::String(s) => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string(), s.clone());
            }
        }
        Value::Bool(b) => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string(), b.to_string());
            }
        }
        Value::Number(n) => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string(), n.to_string());
            }
        }
        other => {
            if !prefix.is_empty() {
                out.insert(
                    prefix.to_string(),
                    serde_json::to_string(other).unwrap_or_default(),
                );
            }
        }
    }
}

fn detect_first_non_ws_byte(path: &Path) -> Result<Option<u8>, InspectError> {
    let mut file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut buf = [0u8; 4096];
    let n = file.read(&mut buf).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let slice = buf[..n]
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(&buf[..n]);
    Ok(slice.iter().copied().find(|b| !b.is_ascii_whitespace()))
}

fn write_csv_row(
    writer: &mut impl Write,
    values: &[String],
    delimiter: char,
    out_path: &Path,
) -> Result<(), InspectError> {
    let mut d_buf = [0u8; 4];
    let d_bytes = delimiter.encode_utf8(&mut d_buf).as_bytes();
    for (idx, val) in values.iter().enumerate() {
        if idx > 0 {
            writer
                .write_all(d_bytes)
                .map_err(|source| InspectError::Io {
                    path: out_path.display().to_string(),
                    source,
                })?;
        }
        write_delimited_field(writer, val, delimiter).map_err(|source| InspectError::Io {
            path: out_path.display().to_string(),
            source,
        })?;
    }
    writer.write_all(b"\n").map_err(|source| InspectError::Io {
        path: out_path.display().to_string(),
        source,
    })
}

/// JSONL 或 JSON 数组 → 分隔符/CSV 流式转换（支持嵌套对象点号扁平化）。
pub fn json_to_csv_with_progress<F>(
    source_path: &Path,
    output_path: &Path,
    options: &JsonToCsvOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<JsonToCsvReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let started = Instant::now();
    let total_bytes = fs::metadata(source_path)
        .map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?
        .len();
    let first = detect_first_non_ws_byte(source_path)?;
    let is_array = first == Some(b'[');
    let detected_format = if is_array { "JSON_ARRAY" } else { "JSONL" }.to_string();

    ensure_distinct_io_paths(&[source_path], &[output_path])?;
    let mut emitter = ProgressEmitter::new(total_bytes.max(1), on_progress);
    let mut atomic = AtomicOutputFile::create(output_path).map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;

    if is_array {
        // JSON 数组模式：单文件解析数组元素并流式写出 CSV（建议 <= 200MB；超大数据推荐 JSONL）
        if total_bytes > 256 * 1024 * 1024 {
            return Err(InspectError::InvalidOption(
                "超过 256 MiB 的单个 JSON 数组请先拆分为 JSONL（每行一个对象）以保持 O(1) 内存"
                    .to_string(),
            ));
        }
        let file = File::open(source_path).map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
        let reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
        let parsed: Value = serde_json::from_reader(reader)
            .map_err(|e| InspectError::InvalidOption(format!("JSON 数组解析失败: {e}")))?;
        let Some(items) = parsed.as_array() else {
            return Err(InspectError::InvalidOption(
                "根节点不是合法 JSON 数组".to_string(),
            ));
        };

        let mut columns = options.columns.clone();
        if columns.is_empty() {
            let mut key_order = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for item in items.iter().take(options.infer_rows.max(1)) {
                let mut flat = BTreeMap::new();
                flatten_value("", item, options.flatten_nested, &mut flat);
                for k in flat.keys() {
                    if seen.insert(k.clone()) {
                        key_order.push(k.clone());
                    }
                }
            }
            columns = key_order;
        }
        if columns.is_empty() {
            return Err(InspectError::InvalidOption(
                "未能在 JSON 数组中推断出有效对象字段列".to_string(),
            ));
        }

        let mut written_rows: u64 = 0;
        {
            let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
                path: output_path.display().to_string(),
                source,
            })?;
            if options.write_header {
                write_csv_row(writer, &columns, options.delimiter, output_path)?;
            }
            let mut row_vals = Vec::with_capacity(columns.len());
            for item in items {
                if is_cancelled(cancel) {
                    return Err(InspectError::Cancelled);
                }
                let mut flat = BTreeMap::new();
                flatten_value("", item, options.flatten_nested, &mut flat);
                row_vals.clear();
                for col in &columns {
                    row_vals.push(flat.remove(col).unwrap_or_default());
                }
                write_csv_row(writer, &row_vals, options.delimiter, output_path)?;
                written_rows += 1;
            }
        }
        atomic.commit().map_err(|source| InspectError::Io {
            path: output_path.display().to_string(),
            source,
        })?;
        emitter.finish(total_bytes, written_rows);
        return Ok(JsonToCsvReport {
            source_path: source_path.display().to_string(),
            output_path: output_path.display().to_string(),
            detected_format,
            columns,
            written_rows,
            skipped_lines: 0,
            elapsed_ms: started.elapsed().as_millis() as u64,
        });
    }

    // JSONL 流式模式：第 1 遍最多采样 infer_rows 行推断列头，第 2 遍 O(单行) 流式转换
    let mut columns = options.columns.clone();
    if columns.is_empty() {
        let file = File::open(source_path).map_err(|source| InspectError::Io {
            path: source_path.display().to_string(),
            source,
        })?;
        let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
        let mut line = String::new();
        let mut seen = std::collections::HashSet::new();
        let mut sampled = 0usize;
        let max_sample = options.infer_rows.max(1);
        while sampled < max_sample {
            line.clear();
            let n = reader
                .read_line(&mut line)
                .map_err(|source| InspectError::Io {
                    path: source_path.display().to_string(),
                    source,
                })?;
            if n == 0 {
                break;
            }
            let trimmed = line.trim().trim_start_matches('\u{FEFF}');
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                let mut flat = BTreeMap::new();
                flatten_value("", &val, options.flatten_nested, &mut flat);
                for k in flat.keys() {
                    if seen.insert(k.clone()) {
                        columns.push(k.clone());
                    }
                }
                sampled += 1;
            }
        }
    }
    if columns.is_empty() {
        return Err(InspectError::InvalidOption(
            "未能在 JSONL 中识别出有效 JSON 对象字段".to_string(),
        ));
    }

    let file = File::open(source_path).map_err(|source| InspectError::Io {
        path: source_path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut line = String::with_capacity(8192);
    let mut processed_bytes: u64 = 0;
    let mut written_rows: u64 = 0;
    let mut skipped_lines: u64 = 0;

    {
        let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
            path: output_path.display().to_string(),
            source,
        })?;
        if options.write_header {
            write_csv_row(writer, &columns, options.delimiter, output_path)?;
        }
        let mut row_vals = Vec::with_capacity(columns.len());
        loop {
            if is_cancelled(cancel) {
                return Err(InspectError::Cancelled);
            }
            line.clear();
            let n = reader
                .read_line(&mut line)
                .map_err(|source| InspectError::Io {
                    path: source_path.display().to_string(),
                    source,
                })?;
            if n == 0 {
                break;
            }
            processed_bytes += n as u64;
            let trimmed = line.trim().trim_start_matches('\u{FEFF}');
            if trimmed.is_empty() {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                skipped_lines += 1;
                continue;
            };
            let mut flat = BTreeMap::new();
            flatten_value("", &val, options.flatten_nested, &mut flat);
            row_vals.clear();
            for col in &columns {
                row_vals.push(flat.remove(col).unwrap_or_default());
            }
            write_csv_row(writer, &row_vals, options.delimiter, output_path)?;
            written_rows += 1;
            emitter.maybe_emit(processed_bytes, written_rows);
        }
    }

    atomic.commit().map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    emitter.finish(total_bytes, written_rows);

    Ok(JsonToCsvReport {
        source_path: source_path.display().to_string(),
        output_path: output_path.display().to_string(),
        detected_format,
        columns,
        written_rows,
        skipped_lines,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn infer_json_scalar(raw: &str, infer_types: bool) -> Value {
    if !infer_types {
        return Value::String(raw.to_string());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Value::Null;
    }
    if trimmed.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    // 保留带前导零的编号/账号为字符串（如 00123）
    if !(trimmed.len() > 1 && trimmed.starts_with('0') && !trimmed.starts_with("0.")) {
        if let Ok(i) = trimmed.parse::<i64>() {
            return Value::Number(i.into());
        }
        if let Ok(f) = trimmed.parse::<f64>() {
            if let Some(num) = serde_json::Number::from_f64(f) {
                return Value::Number(num);
            }
        }
    }
    Value::String(raw.to_string())
}

/// CSV / 分隔符 → JSONL 或 JSON 数组流式转换（O(单行) 恒定内存）。
pub fn csv_to_json_with_progress<F>(
    source_path: &Path,
    output_path: &Path,
    options: &CsvToJsonOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<CsvToJsonReport, InspectError>
where
    F: FnMut(TaskProgress),
{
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
    ensure_distinct_io_paths(&[source_path], &[output_path])?;
    let mut reader = BufReader::with_capacity(IO_BUF_CAPACITY, file);
    let mut atomic = AtomicOutputFile::create(output_path).map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    let mut emitter = ProgressEmitter::new(total_bytes.max(1), on_progress);

    let mut raw = Vec::with_capacity(16 * 1024);
    let mut headers: Vec<String> = Vec::new();
    let mut line_no: u64 = 0;
    let mut written_records: u64 = 0;
    let mut processed_bytes: u64 = 0;

    {
        let writer = atomic.writer_mut().map_err(|source| InspectError::Io {
            path: output_path.display().to_string(),
            source,
        })?;
        if options.output_array {
            writer
                .write_all(b"[\n")
                .map_err(|source| InspectError::Io {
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

            let trimmed_bytes = raw.strip_suffix(b"\n").unwrap_or(&raw);
            let trimmed_bytes = trimmed_bytes.strip_suffix(b"\r").unwrap_or(trimmed_bytes);
            let text = String::from_utf8_lossy(trimmed_bytes);
            let text = if line_no == 1 {
                text.strip_prefix('\u{FEFF}').unwrap_or(&text)
            } else {
                &text
            };
            if text.is_empty() {
                continue;
            }

            let fields = split_delimited_fields(text, options.delimiter, options.csv_quoted);
            if line_no == 1 && options.has_header {
                headers = fields
                    .into_iter()
                    .enumerate()
                    .map(|(i, h)| {
                        let t = h.trim();
                        if t.is_empty() {
                            format!("col_{}", i + 1)
                        } else {
                            t.to_string()
                        }
                    })
                    .collect();
                continue;
            }

            if headers.is_empty() {
                headers = (0..fields.len())
                    .map(|i| format!("col_{}", i + 1))
                    .collect();
            }

            let mut obj = Map::with_capacity(headers.len().max(fields.len()));
            for (idx, val) in fields.iter().enumerate() {
                let key = headers
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| format!("col_{}", idx + 1));
                obj.insert(key, infer_json_scalar(val, options.infer_types));
            }
            let json_line = serde_json::to_string(&Value::Object(obj))
                .map_err(|e| InspectError::InvalidOption(format!("JSON 序列化失败: {e}")))?;

            if options.output_array {
                if written_records > 0 {
                    writer
                        .write_all(b",\n")
                        .map_err(|source| InspectError::Io {
                            path: output_path.display().to_string(),
                            source,
                        })?;
                }
                writer.write_all(b"  ").map_err(|source| InspectError::Io {
                    path: output_path.display().to_string(),
                    source,
                })?;
                writer
                    .write_all(json_line.as_bytes())
                    .map_err(|source| InspectError::Io {
                        path: output_path.display().to_string(),
                        source,
                    })?;
            } else {
                writer
                    .write_all(json_line.as_bytes())
                    .and_then(|()| writer.write_all(b"\n"))
                    .map_err(|source| InspectError::Io {
                        path: output_path.display().to_string(),
                        source,
                    })?;
            }

            written_records += 1;
            emitter.maybe_emit(processed_bytes, written_records);
        }

        if options.output_array {
            writer
                .write_all(if written_records > 0 {
                    b"\n]\n"
                } else {
                    b"]\n"
                })
                .map_err(|source| InspectError::Io {
                    path: output_path.display().to_string(),
                    source,
                })?;
        }
    }

    atomic.commit().map_err(|source| InspectError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    emitter.finish(total_bytes, written_records);

    Ok(CsvToJsonReport {
        source_path: source_path.display().to_string(),
        output_path: output_path.display().to_string(),
        output_format: if options.output_array {
            "JSON_ARRAY".to_string()
        } else {
            "JSONL".to_string()
        },
        written_records,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn converts_jsonl_and_csv_roundtrip_with_nested_flatten() {
        let dir = tempdir().unwrap();
        let jsonl = dir.path().join("in.jsonl");
        let csv = dir.path().join("mid.csv");
        let back = dir.path().join("out.jsonl");
        fs::write(
            &jsonl,
            "{\"id\":1,\"user\":{\"name\":\"张三\"},\"ok\":true}\n\
             {\"id\":2,\"user\":{\"name\":\"李四\"},\"ok\":false}\n",
        )
        .unwrap();

        let r1 = json_to_csv_with_progress(
            &jsonl,
            &csv,
            &JsonToCsvOptions {
                delimiter: ',',
                columns: vec![],
                infer_rows: 100,
                flatten_nested: true,
                write_header: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r1.written_rows, 2);
        assert_eq!(r1.columns, vec!["id", "ok", "user.name"]);
        assert!(fs::read_to_string(&csv).unwrap().contains("1,true,张三"));

        let r2 = csv_to_json_with_progress(
            &csv,
            &back,
            &CsvToJsonOptions {
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                output_array: false,
                infer_types: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r2.written_records, 2);
        let back_txt = fs::read_to_string(&back).unwrap();
        assert!(back_txt.contains("\"id\":1"));
        assert!(back_txt.contains("\"ok\":true"));
    }

    #[test]
    fn converts_no_newline_bin_fixed_and_previews_hex() {
        let dir = tempdir().unwrap();
        let csv = dir.path().join("pay.csv");
        let bin = dir.path().join("pay.bin");
        let back = dir.path().join("pay_back.csv");
        fs::write(&csv, "name,amt\n张三,120\n王五,9\n").unwrap();

        let fields = vec![
            FixedFieldSpec {
                name: "name".to_string(),
                width: 6,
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

        let r1 = convert_bin_fixed_with_progress(
            &csv,
            &bin,
            &BinFixedConvertOptions {
                direction: BinFixedDirection::DelimitedToBin,
                fields: fields.clone(),
                delimiter: ',',
                encoding: ByteWidthEncoding::Gbk,
                csv_quoted: true,
                has_header: true,
                trim_padding: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r1.processed_records, 2);
        assert_eq!(r1.record_byte_width, 12);
        // 严格无换行符：2 条 × 12 字节 = 24 字节
        assert_eq!(fs::metadata(&bin).unwrap().len(), 24);

        let hex = preview_hex_dump(&bin, 0, 64).unwrap();
        assert_eq!(hex.bytes_read, 24);
        assert_eq!(hex.rows.len(), 2);

        let r2 = convert_bin_fixed_with_progress(
            &bin,
            &back,
            &BinFixedConvertOptions {
                direction: BinFixedDirection::BinToDelimited,
                fields,
                delimiter: ',',
                encoding: ByteWidthEncoding::Gbk,
                csv_quoted: true,
                has_header: true,
                trim_padding: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r2.processed_records, 2);
        assert_eq!(r2.trailing_partial_bytes, 0);
        assert_eq!(
            fs::read_to_string(&back).unwrap(),
            "name,amt\n张三,120\n王五,9\n"
        );
    }
}
