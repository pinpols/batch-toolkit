use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::bounded_read::{read_line_bounded, DEFAULT_MAX_LINE_BYTES};
use crate::inspect::{split_delimited_fields, InspectError};
use crate::progress::TaskProgress;
use crate::rules::{
    validate_rules_with_progress, ColumnSchemaRule, RulesValidateOptions, RulesValidateReport,
};
use crate::sample::preview_tail;

pub const OTTOK_SCHEMA_VERSION: &str = "ottok-schema-v1";

/// 尾标（Trailer）自动提取规则：从文件最后一行解析期望笔数与总金额。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrailerSpec {
    #[serde(default)]
    pub enabled: bool,
    pub delimiter: Option<char>,
    pub count_column: Option<usize>,
    pub amount_column: Option<usize>,
}

/// 与 `batch-platform` / `batch-console` 离线对齐的 `.ottok-schema.json` 规则契约。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OttokSchemaContract {
    #[serde(default = "default_schema_version")]
    pub schema_version: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_delimiter")]
    pub delimiter: char,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    pub amount_column: Option<usize>,
    pub trailer: Option<TrailerSpec>,
    #[serde(default)]
    pub column_rules: Vec<ColumnSchemaRule>,
}

fn default_schema_version() -> String {
    OTTOK_SCHEMA_VERSION.to_string()
}

fn default_delimiter() -> char {
    ','
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaValidateReport {
    pub schema_name: String,
    pub extracted_trailer_count: Option<u64>,
    pub extracted_trailer_amount: Option<String>,
    pub rules_report: RulesValidateReport,
}

/// 从文件首行表头快速生成一份默认 `.ottok-schema.json` 模板。
pub fn infer_schema_template(
    path: &Path,
    delimiter: char,
    csv_quoted: bool,
) -> Result<OttokSchemaContract, InspectError> {
    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut raw_first = Vec::with_capacity(4096);
    let _ = read_line_bounded(
        &mut reader,
        &mut raw_first,
        DEFAULT_MAX_LINE_BYTES,
        path,
        None,
    )?;
    let first_line = String::from_utf8_lossy(&raw_first);
    let trimmed = first_line
        .trim_end_matches(&['\r', '\n'][..])
        .trim_start_matches('\u{feff}');
    let fields = split_delimited_fields(trimmed, delimiter, csv_quoted);
    let column_rules = fields
        .into_iter()
        .enumerate()
        .map(|(idx, col)| ColumnSchemaRule {
            column_index: idx,
            name: if col.trim().is_empty() {
                format!("col_{idx}")
            } else {
                col.trim().to_string()
            },
            required: idx == 0,
            min_len: None,
            max_len: None,
            numeric_only: false,
            iso_date: false,
            allowed_values: Vec::new(),
        })
        .collect();

    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("batch_file")
        .to_string();

    Ok(OttokSchemaContract {
        schema_version: OTTOK_SCHEMA_VERSION.to_string(),
        name,
        description: Some("由 OttoK 从样本表头自动推导的离线校验契约".to_string()),
        delimiter,
        csv_quoted,
        has_header: true,
        amount_column: None,
        trailer: None,
        column_rules,
    })
}

/// 按 `.ottok-schema.json` 契约执行全字段校验，支持自动提取尾标笔数与总金额。
pub fn validate_with_schema_with_progress<F>(
    path: &Path,
    contract: &OttokSchemaContract,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<SchemaValidateReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let mut extracted_count: Option<u64> = None;
    let mut extracted_amount: Option<String> = None;

    if let Some(trailer) = &contract.trailer {
        if trailer.enabled {
            let tail = preview_tail(path, 3, None)?;
            if let Some(last_line) = tail.lines.iter().rev().find(|l| !l.trim().is_empty()) {
                let delim = trailer.delimiter.unwrap_or(contract.delimiter);
                let fields = split_delimited_fields(last_line, delim, contract.csv_quoted);
                if let Some(ci) = trailer.count_column {
                    if let Some(raw) = fields.get(ci) {
                        if let Ok(parsed) = raw.trim().parse::<u64>() {
                            extracted_count = Some(parsed);
                        }
                    }
                }
                if let Some(ai) = trailer.amount_column {
                    if let Some(raw) = fields.get(ai) {
                        let trimmed = raw.trim();
                        if !trimmed.is_empty() {
                            extracted_amount = Some(trimmed.to_string());
                        }
                    }
                }
            }
        }
    }

    let options = RulesValidateOptions {
        delimiter: contract.delimiter,
        csv_quoted: contract.csv_quoted,
        has_header: contract.has_header,
        amount_column: contract.amount_column,
        expected_record_count: extracted_count,
        expected_amount_sum: extracted_amount.clone(),
        column_rules: contract.column_rules.clone(),
        max_issues: Some(50),
    };

    let rules_report = validate_rules_with_progress(path, &options, cancel, on_progress)?;

    Ok(SchemaValidateReport {
        schema_name: contract.name.clone(),
        extracted_trailer_count: extracted_count,
        extracted_trailer_amount: extracted_amount,
        rules_report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn infers_and_validates_schema_contract() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("orders.csv");
        std::fs::write(
            &file,
            "order_id,status,amount\nORD001,PAID,10.50\nORD002,PAID,20.00\n",
        )
        .unwrap();

        let mut contract = infer_schema_template(&file, ',', true).unwrap();
        assert_eq!(contract.column_rules.len(), 3);
        contract.amount_column = Some(2);
        contract.column_rules[1].allowed_values = vec!["PAID".to_string(), "INIT".to_string()];

        let report = validate_with_schema_with_progress(&file, &contract, None, |_| {}).unwrap();
        assert!(report.rules_report.passed);
        assert_eq!(report.rules_report.amount_sum.as_deref(), Some("30.50"));
    }
}
