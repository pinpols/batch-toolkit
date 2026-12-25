//! OttoK 纯本地、零后端耦合的批处理大文件流式引擎核心库（覆盖六大业务模块）。

pub mod atomic;
pub mod batch_inspect;
pub mod encoding;
pub mod gzip;
pub mod inspect;
pub mod jsonl;
pub mod mask;
pub mod mock;
pub mod profile;
pub mod progress;
pub mod recipe;
pub mod reconcile;
pub mod rules;
pub mod sample;
pub mod schema;
pub mod search;
pub mod sidecar;
pub mod sniff;
pub mod transform;

pub use atomic::AtomicOutputFile;
pub use batch_inspect::{
    inspect_directory_with_progress, DirectoryInspectItem, DirectoryInspectReport,
};
pub use encoding::{
    detect_encoding, transcode_file_with_progress, EncodingDetectResult, SourceEncoding,
    TranscodeOptions, TranscodeReport,
};
pub use gzip::{
    compress_gzip_with_progress, decompress_gzip_with_progress, inspect_gzip_with_progress,
    GzipInspectOptions, GzipInspectReport, GzipTransformReport,
};
pub use inspect::{
    count_delimited_fields, inspect_file, inspect_file_with_progress, join_delimited_fields,
    split_delimited_fields, FileInspectOptions, FileInspectReport, InspectError, LineIssue,
    SparseLineIndex, SPARSE_INDEX_STRIDE,
};
pub use jsonl::{inspect_jsonl_with_progress, JsonlInspectReport, JsonlIssue, JsonlKeyStat};
pub use mask::{
    apply_mask, mask_file_with_progress, ColumnMaskRule, MaskOptions, MaskReport, MaskStrategy,
};
pub use mock::{
    generate_mock_file_with_progress, MockFormat, MockGenerateOptions, MockGenerateReport,
};
pub use profile::{
    profile_file_with_progress, ColumnProfile, FileProfileReport, ProfileOptions, ValueFrequency,
};
pub use progress::{is_cancelled, new_cancel_token, CancelToken, TaskProgress};
pub use recipe::{
    run_recipe_with_progress, OttokRecipe, RecipeRunReport, RecipeStep, RecipeStepResult,
    OTTOK_RECIPE_VERSION,
};
pub use reconcile::{
    reconcile_files_with_progress, DiffKind, ReconcileDiffItem, ReconcileOptions, ReconcileReport,
};
pub use rules::{
    format_decimal_scaled, parse_decimal_scaled, validate_rules_with_progress, ColumnSchemaRule,
    RulesValidateOptions, RulesValidateReport,
};
pub use sample::{preview_lines, preview_lines_with_index, preview_tail, FilePreview};
pub use schema::{
    infer_schema_template, validate_with_schema_with_progress, OttokSchemaContract,
    SchemaValidateReport, TrailerSpec, OTTOK_SCHEMA_VERSION,
};
pub use search::{search_file_with_progress, FileSearchOptions, FileSearchReport, SearchMatch};
pub use sidecar::{
    default_chk_path, generate_chk_file, generate_chk_file_with_progress, validate_checksum_type,
    validate_safe_file_name, verify_chk_file, verify_chk_file_with_progress, verify_directory_chk,
    verify_directory_chk_with_progress, ChkGenerateOptions, ChkManifest, ChkVerifyResult,
    DirectoryChkItem, DirectoryChkVerifyReport, FileArrivalIntegrityStatus, SidecarError,
    CHECKSUM_SCOPE_RAW_OBJECT, CHECKSUM_TYPE_SHA256, SCHEMA_VERSION_INBOUND,
    SCHEMA_VERSION_OUTBOUND,
};
pub use sniff::{sniff_file, FileSniffResult, LineEndingStyle};
pub use transform::{
    clean_file_with_progress, merge_files_with_progress, normalize_file_with_progress,
    split_file_with_progress, CleanFileReport, MergeOptions, MergeReport, NormalizeOptions,
    NormalizeReport, SplitOptions, SplitReport, SplitShardInfo, TargetLineEnding,
};
