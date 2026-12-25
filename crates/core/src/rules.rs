use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::inspect::{split_delimited_fields, InspectError, LineIssue};
use crate::progress::{is_cancelled, ProgressEmitter, TaskProgress};

/// 精确十进制缩放因子（10^6，支持最多 6 位小数金额精确累加，零浮点误差）。
const DECIMAL_SCALE: i128 = 1_000_000;
const DEFAULT_MAX_ISSUES: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSchemaRule {
    pub column_index: usize,
    pub name: String,
    #[serde(default)]
    pub required: bool,
    pub min_len: Option<usize>,
    pub max_len: Option<usize>,
    #[serde(default)]
    pub numeric_only: bool,
    #[serde(default)]
    pub iso_date: bool,
    #[serde(default)]
    pub allowed_values: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesValidateOptions {
    pub delimiter: char,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    /// 可选：指定金额列（0-based）执行精确十进制汇总累加。
    pub amount_column: Option<usize>,
    /// 可选：期望明细记录数（如来自对账尾标 Trailer）。
    pub expected_record_count: Option<u64>,
    /// 可选：期望金额总和（十进制字符串，如 `"12345.67"`）。
    pub expected_amount_sum: Option<String>,
    #[serde(default)]
    pub column_rules: Vec<ColumnSchemaRule>,
    pub max_issues: Option<usize>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesValidateReport {
    pub file_name: String,
    pub data_records: u64,
    pub violation_count: u64,
    pub amount_sum: Option<String>,
    pub record_count_matched: Option<bool>,
    pub amount_sum_matched: Option<bool>,
    pub passed: bool,
    pub elapsed_ms: u64,
    pub issues: Vec<LineIssue>,
}

/// 流式执行轻量 Schema 列规则校验与精确十进制金额/笔数汇总核对。
pub fn validate_rules_with_progress<F>(
    path: &Path,
    options: &RulesValidateOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<RulesValidateReport, InspectError>
where
    F: FnMut(TaskProgress),
{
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
    let mut emitter = ProgressEmitter::new(total_bytes, on_progress);
    let max_issues = options.max_issues.unwrap_or(DEFAULT_MAX_ISSUES);

    let mut buf = Vec::with_capacity(4096);
    let mut bytes_read: u64 = 0;
    let mut line_no: u64 = 0;
    let mut data_records: u64 = 0;
    let mut violation_count: u64 = 0;
    let mut amount_sum_scaled: i128 = 0;
    let mut issues = Vec::new();

    loop {
        if line_no.is_multiple_of(256) && is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        buf.clear();
        let n = reader
            .read_until(b'\n', &mut buf)
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
        if n == 0 {
            break;
        }
        bytes_read += n as u64;
        line_no += 1;

        if options.has_header && line_no == 1 {
            continue;
        }
        let trimmed = trim_crlf(&buf);
        if trimmed.is_empty() {
            continue;
        }
        data_records += 1;

        let text = String::from_utf8_lossy(trimmed);
        let fields = split_delimited_fields(&text, options.delimiter, options.csv_quoted);

        if let Some(amt_col) = options.amount_column {
            match fields
                .get(amt_col)
                .and_then(|s| parse_decimal_scaled(s.trim()))
            {
                Some(scaled) => amount_sum_scaled = amount_sum_scaled.saturating_add(scaled),
                None => {
                    violation_count += 1;
                    if issues.len() < max_issues {
                        issues.push(LineIssue {
                            line_number: line_no,
                            kind: "INVALID_AMOUNT".to_string(),
                            detail: format!("第 {} 列金额格式非法", amt_col + 1),
                        });
                    }
                }
            }
        }

        for rule in &options.column_rules {
            let val = fields
                .get(rule.column_index)
                .map(String::as_str)
                .unwrap_or("")
                .trim();
            if let Some(reason) = validate_cell(val, rule) {
                violation_count += 1;
                if issues.len() < max_issues {
                    issues.push(LineIssue {
                        line_number: line_no,
                        kind: "SCHEMA_VIOLATION".to_string(),
                        detail: format!("[{}] {reason}", rule.name),
                    });
                }
            }
        }

        emitter.maybe_emit(bytes_read, line_no);
    }

    let amount_sum = options
        .amount_column
        .map(|_| format_decimal_scaled(amount_sum_scaled));
    let record_count_matched = options.expected_record_count.map(|exp| exp == data_records);
    let amount_sum_matched = options
        .expected_amount_sum
        .as_deref()
        .and_then(|s| parse_decimal_scaled(s.trim()))
        .map(|exp| exp == amount_sum_scaled);

    let passed = violation_count == 0
        && record_count_matched.unwrap_or(true)
        && amount_sum_matched.unwrap_or(true);

    emitter.finish(bytes_read, line_no);
    let (elapsed_ms, _) = emitter.elapsed_and_throughput(bytes_read);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    Ok(RulesValidateReport {
        file_name,
        data_records,
        violation_count,
        amount_sum,
        record_count_matched,
        amount_sum_matched,
        passed,
        elapsed_ms,
        issues,
    })
}

fn validate_cell(val: &str, rule: &ColumnSchemaRule) -> Option<String> {
    if val.is_empty() {
        return rule.required.then(|| "必填字段为空".to_string());
    }
    let char_len = val.chars().count();
    if let Some(min) = rule.min_len {
        if char_len < min {
            return Some(format!("长度不足（最小 {min}，实际 {char_len}）"));
        }
    }
    if let Some(max) = rule.max_len {
        if char_len > max {
            return Some(format!("长度超限（最大 {max}，实际 {char_len}）"));
        }
    }
    if rule.numeric_only && parse_decimal_scaled(val).is_none() {
        return Some(format!("非合法数值：{val}"));
    }
    if rule.iso_date && !is_iso_date(val) {
        return Some(format!("非 YYYY-MM-DD 日期：{val}"));
    }
    if !rule.allowed_values.is_empty() && !rule.allowed_values.iter().any(|v| v == val) {
        return Some(format!("枚举值非法：{val}"));
    }
    None
}

fn is_iso_date(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let year: Option<u32> = s[0..4].parse().ok();
    let month: Option<u32> = s[5..7].parse().ok();
    let day: Option<u32> = s[8..10].parse().ok();
    matches!(
        (year, month, day),
        (Some(1900..=2999), Some(1..=12), Some(1..=31))
    )
}

/// 解析十进制金额字符串为缩放 10^6 的 `i128`（零浮点精度损失）。
pub fn parse_decimal_scaled(input: &str) -> Option<i128> {
    if input.is_empty() {
        return None;
    }
    let (neg, rest) = if let Some(s) = input.strip_prefix('-') {
        (true, s)
    } else if let Some(s) = input.strip_prefix('+') {
        (false, s)
    } else {
        (false, input)
    };
    let (int_part, frac_part) = match rest.split_once('.') {
        Some((i, f)) => (i, f),
        None => (rest, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.bytes().all(|b| b.is_ascii_digit())
        || !frac_part.bytes().all(|b| b.is_ascii_digit())
        || frac_part.len() > 6
    {
        return None;
    }
    let int_val: i128 = if int_part.is_empty() {
        0
    } else {
        int_part.parse().ok()?
    };
    let mut frac_val: i128 = if frac_part.is_empty() {
        0
    } else {
        frac_part.parse().ok()?
    };
    for _ in 0..(6 - frac_part.len()) {
        frac_val *= 10;
    }
    let combined = int_val.checked_mul(DECIMAL_SCALE)?.checked_add(frac_val)?;
    Some(if neg { -combined } else { combined })
}

pub fn format_decimal_scaled(scaled: i128) -> String {
    let neg = scaled < 0;
    let abs = scaled.unsigned_abs();
    let int_part = abs / (DECIMAL_SCALE as u128);
    let frac_part = abs % (DECIMAL_SCALE as u128);
    let sign = if neg { "-" } else { "" };
    if frac_part == 0 {
        format!("{sign}{int_part}.00")
    } else {
        let mut frac_str = format!("{frac_part:06}");
        while frac_str.len() > 2 && frac_str.ends_with('0') {
            frac_str.pop();
        }
        format!("{sign}{int_part}.{frac_str}")
    }
}

fn trim_crlf(buf: &[u8]) -> &[u8] {
    let without_lf = buf.strip_suffix(b"\n").unwrap_or(buf);
    without_lf.strip_suffix(b"\r").unwrap_or(without_lf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn validates_schema_and_exact_decimal_sum() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("ledger.csv");
        fs::write(
            &data,
            "date,amount,status\n2026-12-24,0.10,OK\n2026-12-24,0.20,OK\n",
        )
        .unwrap();

        let report = validate_rules_with_progress(
            &data,
            &RulesValidateOptions {
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                amount_column: Some(1),
                expected_record_count: Some(2),
                expected_amount_sum: Some("0.30".to_string()),
                column_rules: vec![
                    ColumnSchemaRule {
                        column_index: 0,
                        name: "bizDate".to_string(),
                        required: true,
                        min_len: None,
                        max_len: None,
                        numeric_only: false,
                        iso_date: true,
                        allowed_values: vec![],
                    },
                    ColumnSchemaRule {
                        column_index: 2,
                        name: "status".to_string(),
                        required: true,
                        min_len: None,
                        max_len: None,
                        numeric_only: false,
                        iso_date: false,
                        allowed_values: vec!["OK".to_string(), "FAIL".to_string()],
                    },
                ],
                max_issues: Some(20),
            },
            None,
            |_| {},
        )
        .unwrap();

        assert!(report.passed);
        assert_eq!(report.amount_sum.as_deref(), Some("0.30"));
        assert_eq!(report.record_count_matched, Some(true));
        assert_eq!(report.amount_sum_matched, Some(true));
    }
}
