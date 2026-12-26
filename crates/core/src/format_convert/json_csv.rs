use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use serde_json::{Map, Value};

use crate::atomic::AtomicOutputFile;
use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{split_delimited_fields, write_delimited_field, InspectError};
use crate::path_guard::ensure_distinct_io_paths;
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

use super::{
    CsvToJsonOptions, CsvToJsonReport, JsonToCsvOptions, JsonToCsvReport, IO_BUF_CAPACITY,
};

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

pub(super) fn write_csv_row(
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
        let mut raw_line = Vec::with_capacity(4096);
        let mut seen = std::collections::HashSet::new();
        let mut sampled = 0usize;
        let max_sample = options.infer_rows.max(1);
        while sampled < max_sample {
            let n = read_line_bounded(
                &mut reader,
                &mut raw_line,
                DEFAULT_MAX_LINE_BYTES,
                source_path,
                cancel,
            )?;
            if n == 0 {
                break;
            }
            let line = String::from_utf8_lossy(&raw_line);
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
    let mut raw_line = Vec::with_capacity(8192);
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
            let n = read_line_bounded(
                &mut reader,
                &mut raw_line,
                DEFAULT_MAX_LINE_BYTES,
                source_path,
                cancel,
            )?;
            if n == 0 {
                break;
            }
            processed_bytes += n as u64;
            let line = String::from_utf8_lossy(&raw_line);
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
