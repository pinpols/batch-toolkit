//! OttoK 纯本地、零后端耦合的批处理大文件流式引擎核心库（覆盖六大业务模块）。

pub mod ai_context;
pub mod align;
pub mod atomic;
pub mod batch_inspect;
pub mod bounded_read;
pub mod encoding;
pub mod format_convert;
pub mod gzip;
pub mod inspect;
pub mod jsonl;
pub mod log_ops;
pub mod mask;
pub mod mcp_setup;
pub mod mock;
pub mod path_guard;
pub mod profile;
pub mod progress;
pub mod recipe;
pub mod reconcile;
pub mod rename;
pub mod rules;
pub mod sample;
pub mod schema;
pub mod search;
pub mod sidecar;
pub mod sniff;
pub mod tool_registry;
pub mod transform;

pub use ai_context::{
    HeaderHint, compute_payload_digest, detect_credential_header_columns,
    detect_header_mask_strategy, detect_sensitive_header_columns, is_credential_header,
    looks_like_header_line, redact_delimited_row, redact_secrets, redact_text,
    sanitize_chk_verify_result, sanitize_directory_chk_report, sanitize_directory_inspect_report,
    sanitize_file_label, sanitize_inspect_report, sanitize_log_analyze_report, sanitize_preview,
    sanitize_preview_with_header, sanitize_preview_with_header_hint, sanitize_profile_report,
    sanitize_profile_report_with_header, sanitize_profile_report_with_header_hint,
    sanitize_reconcile_report, sanitize_reconcile_report_with_header,
    sanitize_reconcile_report_with_header_hint, sanitize_search_report,
    sanitize_search_report_with_header, sanitize_search_report_with_header_hint,
    sanitize_sniff_result, strip_absolute_paths_in_text, strip_known_paths_in_text,
    truncate_utf8_bytes, wrap_untrusted_context,
};
pub use align::{
    ByteWidthEncoding, ColumnSplitGroup, ColumnSplitOptions, ColumnSplitReport,
    DelimitedAlignOptions, DelimitedAlignReport, FixedAlignSide, FixedConvertDirection,
    FixedConvertOptions, FixedConvertReport, FixedFieldSpec, FixedWidthOptions, FixedWidthReport,
    OverflowPolicy, align_delimited_file_with_progress, check_or_align_fixed_width_with_progress,
    convert_fixed_delimited_with_progress, split_by_column_with_progress,
};
pub use atomic::AtomicOutputFile;
pub use batch_inspect::{
    BoundedDirectoryInspectReport, DirectoryInspectItem, DirectoryInspectOptions,
    DirectoryInspectReport, inspect_directory_bounded, inspect_directory_with_progress,
};
pub use encoding::{
    EncodingDetectResult, SourceEncoding, TranscodeOptions, TranscodeReport, detect_encoding,
    transcode_file_with_progress,
};
pub use format_convert::{
    BinFixedConvertOptions, BinFixedConvertReport, BinFixedDirection, CsvToJsonOptions,
    CsvToJsonReport, HexDumpReport, HexDumpRow, JsonToCsvOptions, JsonToCsvReport,
    convert_bin_fixed_with_progress, csv_to_json_with_progress, json_to_csv_with_progress,
    preview_hex_dump,
};
pub use gzip::{
    GzipInspectOptions, GzipInspectReport, GzipTransformReport, compress_gzip_with_progress,
    decompress_gzip_with_progress, inspect_gzip_with_progress,
};
pub use inspect::{
    FileInspectOptions, FileInspectReport, InspectError, LineIssue, SPARSE_INDEX_STRIDE,
    SparseLineIndex, count_delimited_fields, inspect_file, inspect_file_with_progress,
    join_delimited_fields, split_delimited_fields,
};
pub use jsonl::{JsonlInspectReport, JsonlIssue, JsonlKeyStat, inspect_jsonl_with_progress};
pub use log_ops::{
    LogAnalyzeOptions, LogAnalyzeReport, LogErrorCluster, LogLevel, LogMinuteBucket,
    LogTimeSliceOptions, LogTimeSliceReport, LogTraceExtractOptions, LogTraceExtractReport,
    analyze_log_with_progress, extract_line_timestamp, extract_log_trace_with_progress,
    slice_log_by_time_with_progress,
};
pub use mask::{
    ColumnMaskRule, MaskOptions, MaskReport, MaskStrategy, apply_mask, mask_file_with_progress,
};
pub use mcp_setup::{
    DEFAULT_DOCTOR_TIMEOUT_MS, DEFAULT_MCP_SERVER_NAME, McpApplyResult, McpConfigFormat,
    McpConfigScope, McpDoctorCheck, McpDoctorReport, McpHost, McpHostStatus, McpSetupPreview,
    McpSetupRequest, apply_mcp_setup, build_mcp_args, inspect_mcp_host_status,
    inspect_mcp_host_statuses, preview_mcp_setup, resolve_host_config_path, resolve_user_home_dir,
    run_mcp_doctor, uninstall_mcp_setup, validate_server_name,
};
pub use mock::{
    MockFormat, MockGenerateOptions, MockGenerateReport, generate_mock_file_with_progress,
};
pub use path_guard::{PathJail, ensure_distinct_io_paths, reject_special_input_path};
pub use profile::{
    ColumnProfile, FileProfileReport, MAX_PROFILE_COLUMNS, ProfileOptions, ValueFrequency,
    profile_file_with_progress,
};
pub use progress::{CancelToken, TaskProgress, is_cancelled, new_cancel_token};
pub use recipe::{
    OTTOK_RECIPE_VERSION, OttokRecipe, RecipeRunReport, RecipeStep, RecipeStepResult,
    run_recipe_with_progress,
};
pub use reconcile::{
    DiffKind, ReconcileDiffItem, ReconcileOptions, ReconcileReport, reconcile_files_with_progress,
};
pub use rename::{
    BatchRenameExecuteReport, BatchRenameOptions, BatchRenamePreviewReport, RenameCaseMode,
    RenameJournalEntry, RenamePlanItem, execute_batch_rename, preview_batch_rename,
    undo_batch_rename,
};
pub use rules::{
    ColumnSchemaRule, RulesValidateOptions, RulesValidateReport, format_decimal_scaled,
    parse_decimal_scaled, validate_rules_with_progress,
};
pub use sample::{
    BudgetedPreview, FilePreview, preview_lines, preview_lines_budgeted, preview_lines_with_index,
    preview_tail, preview_tail_budgeted,
};
pub use schema::{
    OTTOK_SCHEMA_VERSION, OttokSchemaContract, SchemaValidateReport, TrailerSpec,
    infer_schema_template, validate_with_schema_with_progress,
};
pub use search::{FileSearchOptions, FileSearchReport, SearchMatch, search_file_with_progress};
pub use sidecar::{
    BoundedDirectoryChkVerifyReport, CHECKSUM_SCOPE_RAW_OBJECT, CHECKSUM_TYPE_SHA256,
    ChkGenerateOptions, ChkManifest, ChkVerifyResult, DirectoryChkItem, DirectoryChkOptions,
    DirectoryChkVerifyReport, FileArrivalIntegrityStatus, SCHEMA_VERSION_INBOUND,
    SCHEMA_VERSION_OUTBOUND, SidecarError, default_chk_path, generate_chk_file,
    generate_chk_file_with_progress, validate_checksum_type, validate_safe_file_name,
    verify_chk_file, verify_chk_file_with_progress, verify_directory_chk,
    verify_directory_chk_bounded, verify_directory_chk_with_progress,
};
pub use sniff::{FileSniffResult, LineEndingStyle, sniff_file};
pub use tool_registry::{
    ArtifactKind, BudgetMeta, DataAccessLevel, ReadBudget, ToolAccessLevel, ToolSpec, all_tools,
    find_mcp_tool, find_tool, mcp_analysis_tools,
};
pub use transform::{
    CleanFileReport, MergeOptions, MergeReport, NormalizeOptions, NormalizeReport, SplitOptions,
    SplitReport, SplitShardInfo, TargetLineEnding, clean_file_with_progress,
    merge_files_with_progress, normalize_file_with_progress, split_file_with_progress,
};
