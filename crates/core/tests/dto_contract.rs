use std::path::Path;

use batch_toolkit_core::{
    BatchRenameExecuteReport, ColumnSplitReport, DelimitedAlignReport, FileProfileReport,
    FileSearchReport, JsonToCsvReport, LogAnalyzeReport, MaskReport, ReconcileReport,
};
use serde_json::Value;

fn assert_json_keys_exist_in_ts(dto_name: &str, value: Value, ts_source: &str) {
    let obj = value
        .as_object()
        .unwrap_or_else(|| panic!("{dto_name} must serialize to a JSON object"));
    for key in obj.keys() {
        let field_decl = format!("{key}:");
        let opt_decl = format!("{key}?:");
        assert!(
            ts_source.contains(&field_decl) || ts_source.contains(&opt_decl),
            "Rust DTO {dto_name} 序列化字段 `{key}` 未在前端 TypeScript 类型定义中找到，请同步更新 src/types/*.ts"
        );
    }
}

#[test]
fn core_dto_camel_case_fields_stay_in_sync_with_frontend_types() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let toolkit_ts = std::fs::read_to_string(root.join("src/types/toolkit.ts")).unwrap();
    let ops_ts = std::fs::read_to_string(root.join("src/types/ops.ts")).unwrap();
    let combined_ts = format!("{toolkit_ts}\n{ops_ts}");

    let reconcile = ReconcileReport {
        left_file: "a.csv".into(),
        right_file: "b.csv".into(),
        left_records: 2,
        right_records: 2,
        matched_count: 1,
        left_only_count: 0,
        right_only_count: 0,
        mismatch_count: 1,
        duplicate_left_keys: 1,
        duplicate_right_keys: 1,
        identical: false,
        key_limit_reached: false,
        elapsed_ms: 1,
        exported_path: None,
        diffs: vec![],
    };
    assert_json_keys_exist_in_ts(
        "ReconcileReport",
        serde_json::to_value(reconcile).unwrap(),
        &combined_ts,
    );

    let mask = MaskReport {
        output_path: "out.csv".into(),
        chk_path: None,
        total_lines: 10,
        masked_cells: 5,
        elapsed_ms: 1,
    };
    assert_json_keys_exist_in_ts(
        "MaskReport",
        serde_json::to_value(mask).unwrap(),
        &combined_ts,
    );

    let search = FileSearchReport {
        file_name: "a.csv".into(),
        scanned_lines: 10,
        total_matches: 2,
        elapsed_ms: 1,
        exported_path: None,
        matches: vec![],
    };
    assert_json_keys_exist_in_ts(
        "FileSearchReport",
        serde_json::to_value(search).unwrap(),
        &combined_ts,
    );

    let split_col = ColumnSplitReport {
        source_path: "a.csv".into(),
        output_dir: "out".into(),
        total_data_lines: 2,
        group_count: 2,
        groups: vec![],
        elapsed_ms: 1,
    };
    assert_json_keys_exist_in_ts(
        "ColumnSplitReport",
        serde_json::to_value(split_col).unwrap(),
        &combined_ts,
    );

    let align = DelimitedAlignReport {
        source_path: "a.csv".into(),
        output_path: "b.csv".into(),
        total_lines: 10,
        unchanged_lines: 9,
        padded_lines: 1,
        overflow_fixed_lines: 0,
        invalid_utf8_lines: 0,
        elapsed_ms: 1,
    };
    assert_json_keys_exist_in_ts(
        "DelimitedAlignReport",
        serde_json::to_value(align).unwrap(),
        &combined_ts,
    );

    let rename = BatchRenameExecuteReport {
        renamed_count: 1,
        skipped_count: 0,
        journal: vec![],
    };
    assert_json_keys_exist_in_ts(
        "BatchRenameExecuteReport",
        serde_json::to_value(rename).unwrap(),
        &combined_ts,
    );

    let json2csv = JsonToCsvReport {
        source_path: "a.jsonl".into(),
        output_path: "a.csv".into(),
        detected_format: "JSONL".into(),
        columns: vec!["id".into()],
        written_rows: 1,
        skipped_lines: 0,
        elapsed_ms: 1,
    };
    assert_json_keys_exist_in_ts(
        "JsonToCsvReport",
        serde_json::to_value(json2csv).unwrap(),
        &combined_ts,
    );

    let log_analyze = LogAnalyzeReport {
        path: "app.log".into(),
        file_size_bytes: 128,
        total_lines: 10,
        total_events: 5,
        error_events: 1,
        warn_events: 1,
        info_events: 3,
        debug_events: 0,
        multiline_events: 0,
        first_timestamp: None,
        last_timestamp: None,
        minute_buckets: vec![],
        top_errors: vec![],
        elapsed_ms: 1,
    };
    assert_json_keys_exist_in_ts(
        "LogAnalyzeReport",
        serde_json::to_value(log_analyze).unwrap(),
        &combined_ts,
    );

    let profile = FileProfileReport {
        file_path: "data.csv".into(),
        total_rows: 10,
        column_count: 1025,
        columns: vec![],
        elapsed_ms: 1,
        omitted_columns: 1,
        truncated_headers: 0,
    };
    assert_json_keys_exist_in_ts(
        "FileProfileReport",
        serde_json::to_value(profile).unwrap(),
        &combined_ts,
    );
}
