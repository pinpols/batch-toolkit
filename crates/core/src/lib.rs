//! OttoK 纯本地、零后端耦合的批处理大文件流式引擎核心库（覆盖六大业务模块）。

pub mod inspect;
pub mod mask;
pub mod mock;
pub mod progress;
pub mod reconcile;
pub mod rules;
pub mod sample;
pub mod search;
pub mod sidecar;
pub mod sniff;
pub mod transform;

pub use inspect::{
    count_delimited_fields, inspect_file, inspect_file_with_progress, join_delimited_fields,
    split_delimited_fields, FileInspectOptions, FileInspectReport, InspectError, LineIssue,
    SparseLineIndex, SPARSE_INDEX_STRIDE,
};
pub use mask::{
    apply_mask, mask_file_with_progress, ColumnMaskRule, MaskOptions, MaskReport, MaskStrategy,
};
pub use mock::{
    generate_mock_file_with_progress, MockFormat, MockGenerateOptions, MockGenerateReport,
};
pub use progress::{is_cancelled, new_cancel_token, CancelToken, TaskProgress};
pub use reconcile::{
    reconcile_files_with_progress, DiffKind, ReconcileDiffItem, ReconcileOptions, ReconcileReport,
};
pub use rules::{
    format_decimal_scaled, parse_decimal_scaled, validate_rules_with_progress, ColumnSchemaRule,
    RulesValidateOptions, RulesValidateReport,
};
pub use sample::{preview_lines, preview_lines_with_index, preview_tail, FilePreview};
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
