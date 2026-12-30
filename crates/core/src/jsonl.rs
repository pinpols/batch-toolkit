use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bounded_read::{DEFAULT_MAX_LINE_BYTES, read_line_bounded};
use crate::inspect::InspectError;
use crate::progress::{ProgressEmitter, TaskProgress, is_cancelled};

const IO_BUF_SIZE: usize = 256 * 1024;
const MAX_TRACKED_KEYS: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonlKeyStat {
    pub key: String,
    pub present_count: u64,
    pub null_count: u64,
    pub dominant_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonlIssue {
    pub line_number: u64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonlInspectReport {
    pub file_path: String,
    pub byte_size: u64,
    pub total_lines: u64,
    pub valid_objects: u64,
    pub invalid_lines: u64,
    pub keys: Vec<JsonlKeyStat>,
    pub issues: Vec<JsonlIssue>,
    pub healthy: bool,
    pub elapsed_ms: u64,
}

#[derive(Default)]
struct KeyAcc {
    present: u64,
    nulls: u64,
    types: BTreeMap<&'static str, u64>,
}

fn json_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn map_io(path: &Path, source: std::io::Error) -> InspectError {
    InspectError::Io {
        path: path.display().to_string(),
        source,
    }
}

/// 流式校验 JSONL / NDJSON 文件，并统计顶层字段覆盖率与主类型。
pub fn inspect_jsonl_with_progress<F>(
    path: &Path,
    max_issues: usize,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<JsonlInspectReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let byte_size = std::fs::metadata(path).map_err(|e| map_io(path, e))?.len();
    let mut reader =
        BufReader::with_capacity(IO_BUF_SIZE, File::open(path).map_err(|e| map_io(path, e))?);
    let mut emitter = ProgressEmitter::new(byte_size, on_progress);

    let mut total_lines: u64 = 0;
    let mut valid_objects: u64 = 0;
    let mut invalid_lines: u64 = 0;
    let mut bytes_read: u64 = 0;
    let mut key_map: BTreeMap<String, KeyAcc> = BTreeMap::new();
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
        bytes_read += n as u64;
        total_lines += 1;

        let trimmed = raw_buf
            .strip_suffix(b"\r\n")
            .or_else(|| raw_buf.strip_suffix(b"\n"))
            .unwrap_or(&raw_buf);
        let slice = if total_lines == 1 {
            trimmed.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(trimmed)
        } else {
            trimmed
        };
        if slice.iter().all(u8::is_ascii_whitespace) {
            continue;
        }

        match std::str::from_utf8(slice) {
            Ok(text) => match serde_json::from_str::<Value>(text) {
                Ok(Value::Object(obj)) => {
                    valid_objects += 1;
                    for (k, v) in obj {
                        if !key_map.contains_key(&k) && key_map.len() >= MAX_TRACKED_KEYS {
                            continue;
                        }
                        let acc = key_map.entry(k).or_default();
                        acc.present += 1;
                        if v.is_null() {
                            acc.nulls += 1;
                        }
                        *acc.types.entry(json_type_name(&v)).or_insert(0) += 1;
                    }
                }
                Ok(_) => {
                    invalid_lines += 1;
                    if issues.len() < max_issues {
                        issues.push(JsonlIssue {
                            line_number: total_lines,
                            detail: "顶层不是 JSON Object（期望 {...}）".to_string(),
                        });
                    }
                }
                Err(e) => {
                    invalid_lines += 1;
                    if issues.len() < max_issues {
                        issues.push(JsonlIssue {
                            line_number: total_lines,
                            detail: format!("JSON 解析失败：{e}"),
                        });
                    }
                }
            },
            Err(_) => {
                invalid_lines += 1;
                if issues.len() < max_issues {
                    issues.push(JsonlIssue {
                        line_number: total_lines,
                        detail: "非法 UTF-8 字节序列".to_string(),
                    });
                }
            }
        }

        emitter.maybe_emit(bytes_read, total_lines);
    }

    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);
    emitter.finish(bytes_read, total_lines);

    let keys = key_map
        .into_iter()
        .map(|(key, acc)| {
            let dominant_type = acc
                .types
                .into_iter()
                .max_by_key(|(_, count)| *count)
                .map_or_else(|| "unknown".to_string(), |(t, _)| t.to_string());
            JsonlKeyStat {
                key,
                present_count: acc.present,
                null_count: acc.nulls,
                dominant_type,
            }
        })
        .collect();

    Ok(JsonlInspectReport {
        file_path: path.to_string_lossy().to_string(),
        byte_size,
        total_lines,
        valid_objects,
        invalid_lines,
        keys,
        issues,
        healthy: invalid_lines == 0,
        elapsed_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn inspects_jsonl_and_reports_invalid_line() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("events.jsonl");
        std::fs::write(
            &file,
            "{\"id\":1,\"name\":\"Alice\"}\n{\"id\":2,\"name\":null}\n{broken json}\n",
        )
        .unwrap();

        let report = inspect_jsonl_with_progress(&file, 20, None, |_| {}).unwrap();
        assert_eq!(report.valid_objects, 2);
        assert_eq!(report.invalid_lines, 1);
        assert!(!report.healthy);
        assert_eq!(report.issues[0].line_number, 3);
        assert!(
            report
                .keys
                .iter()
                .any(|k| k.key == "name" && k.null_count == 1)
        );
    }
}
