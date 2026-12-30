//! MCP 分析工具分发运行时：将 `batch_toolkit_core` 的 10 个只读/受控临时空间分析工具接入 `ottok mcp`。
//!
//! 安全不变式：
//! 1. 仅暴露 `mcp_analysis_tools()`（严格 10 个工具，零写盘/变更工具）；
//! 2. 拒绝任何未在 `ToolSpec.input_schema.properties` 中声明的未知参数（包含 `exportPath` / `exportDiffPath`）；
//! 3. 所有输入路径（含 `ottok_chk_verify` 的显式/隐式配对 `.chk` 与目录扫描的全部子成员）均经 `PathJail` 强校验；
//! 4. 所有工具返回均经 `ai_context::sanitize_*` 按 `DataAccessLevel` 脱敏、剥离绝对路径并受响应字节预算与超时约束。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use batch_toolkit_core::{
    analyze_log_with_progress, default_chk_path, detect_header_mask_strategy, find_mcp_tool,
    inspect::for_each_delimited_field, inspect_directory_bounded, inspect_file_with_progress,
    is_credential_header, looks_like_header_line, mcp_analysis_tools, preview_lines_budgeted,
    preview_tail_budgeted, profile_file_with_progress, reconcile_files_with_progress,
    redact_secrets, sanitize_chk_verify_result, sanitize_directory_chk_report,
    sanitize_directory_inspect_report, sanitize_file_label, sanitize_inspect_report,
    sanitize_log_analyze_report, sanitize_preview_with_header_hint,
    sanitize_profile_report_with_header_hint, sanitize_reconcile_report_with_header_hint,
    sanitize_search_report_with_header_hint, sanitize_sniff_result, search_file_with_progress,
    sniff_file, strip_known_paths_in_text, verify_chk_file_with_progress,
    verify_directory_chk_bounded, BudgetMeta, DataAccessLevel, DirectoryChkOptions,
    DirectoryInspectOptions, FileInspectOptions, FileSearchOptions, HeaderHint, InspectError,
    LogAnalyzeOptions, PathJail, ProfileOptions, ReadBudget, ReconcileOptions, SidecarError,
    TaskProgress, ToolSpec,
};
use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::args::McpDataLevelArg;

use super::McpServerConfig;

/// 单次 MCP 工具硬超时上限（60 秒，严禁客户端传入 `u64::MAX` 绕过服务端预算或触发 Windows `Instant` 溢出）。
const MAX_TOOL_DURATION_MS: u64 = 60_000;
const MIN_TOOL_DURATION_MS: u64 = 100;
const DEFAULT_TOOL_DURATION_MS: u64 = 30_000;

/// 目录级工具累计扫描字节硬上限（2 GiB）。
const MAX_DIR_SCAN_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// `ottok_inspect` `skipFooterLines` 硬上限（防止大宽行文件 `footer_window` 内存放大）。
const MAX_SKIP_FOOTER_LINES: usize = 256;

/// 常见分隔符候选（用于未显式传入 `delimiter` 时探测敏感表头）。
const HEADER_SNIFF_DELIMITERS: [char; 4] = [',', '|', '\t', ';'];

/// 首行表头探测最大读取字节数（512 KiB，确保 1,025+ 列超宽表头完整读取，超出则触发 fail-closed 保护）。
const HEADER_PEEK_MAX_BYTES: usize = 512 * 1024;

/// 工具执行错误（由外层映射为 JSON-RPC `-32800` 或 `tools/call` `isError: true`）。
#[derive(Debug)]
pub enum ToolExecutionError {
    Cancelled,
    Domain { code: String, message: String },
}

/// 单次工具调用上下文（取消令牌、进度回调与响应字节预算）。
pub struct ToolContext<'a> {
    pub max_response_bytes: usize,
    pub cancel: &'a AtomicBool,
    pub on_progress: &'a mut dyn FnMut(TaskProgress),
}

/// 统一 MCP 工具响应封套（全部字段使用 camelCase）。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpToolEnvelope<T: Serialize> {
    tool: String,
    data_level: DataAccessLevel,
    redaction_count: usize,
    budget: BudgetMeta,
    #[serde(skip_serializing_if = "Option::is_none")]
    truncation_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped_files: Option<usize>,
    data: T,
}

/// 工具运行时（持有路径围栏与数据访问等级）。
pub struct ToolRuntime {
    jail: PathJail,
    data_level: DataAccessLevel,
    tools: Vec<ToolSpec>,
}

impl ToolRuntime {
    /// 启动时校验并规范化路径围栏，非法 `--allow-dir` 立即拒绝启动。
    pub fn new(config: &McpServerConfig) -> Result<Self, String> {
        let jail = PathJail::new(config.allowed_dirs.clone(), config.unrestricted_paths)
            .map_err(|err| format!("初始化路径围栏失败: {err}"))?;
        let data_level = to_core_data_level(config.data_level);
        let tools = mcp_analysis_tools();
        Ok(Self {
            jail,
            data_level,
            tools,
        })
    }

    /// 生成符合 MCP 2024-11-05 规范的 `tools/list` 数组。
    pub fn list_tools_json(&self) -> Vec<Value> {
        self.tools
            .iter()
            .map(|spec| {
                json!({
                    "name": spec.name,
                    "description": spec.description,
                    "inputSchema": spec.input_schema,
                })
            })
            .collect()
    }

    /// 计算本次工具调用的有效超时毫秒数（收口至 `[100, 60_000]`，覆盖全部 10 个工具）。
    pub fn effective_timeout_ms(&self, tool_name: &str, arguments: &Value) -> u64 {
        let spec_default = find_mcp_tool(tool_name)
            .and_then(|s| s.default_budget)
            .map(|b| b.max_duration_ms)
            .unwrap_or(DEFAULT_TOOL_DURATION_MS);

        let requested = arguments
            .as_object()
            .and_then(|m| m.get("maxDurationMs"))
            .and_then(Value::as_u64)
            .unwrap_or(spec_default);

        requested.clamp(MIN_TOOL_DURATION_MS, MAX_TOOL_DURATION_MS)
    }

    /// 校验工具权限、入参 Schema 与路径围栏后执行对应只读/受控临时空间分析工具。
    pub fn execute_tool(
        &self,
        name: &str,
        arguments: &Value,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let Some(spec) = find_mcp_tool(name) else {
            return Err(ToolExecutionError::Domain {
                code: "UNKNOWN_TOOL".to_string(),
                message: format!("工具 '{name}' 未注册或不允许通过只读分析型 MCP 通道调用"),
            });
        };

        let Some(args) = arguments.as_object() else {
            return Err(invalid_arg("arguments 必须为 JSON 对象"));
        };

        validate_allowed_keys(&spec, args)?;
        // 统一校验全部 10 个工具可选的 maxDurationMs 类型与下限（上限由服务端安全收敛至 60_000 ms）。
        let _ = optional_u64_min(args, "maxDurationMs", MIN_TOOL_DURATION_MS)?;

        // 为响应封套与 JSON-RPC 线缆包装预留空间，确保核心清洗器按紧凑预算裁剪。
        let inner_budget_bytes = ctx.max_response_bytes.saturating_sub(320).max(64);

        match name {
            "ottok_sniff" => self.run_sniff(args),
            "ottok_inspect" => self.run_inspect(args, inner_budget_bytes, ctx),
            "ottok_inspect_dir" => self.run_inspect_dir(args, inner_budget_bytes, ctx),
            "ottok_profile" => self.run_profile(args, inner_budget_bytes, ctx),
            "ottok_preview" => self.run_preview(args, inner_budget_bytes, ctx),
            "ottok_search" => self.run_search(args, inner_budget_bytes, ctx),
            "ottok_chk_verify" => self.run_chk_verify(args, inner_budget_bytes, ctx),
            "ottok_chk_verify_dir" => self.run_chk_verify_dir(args, inner_budget_bytes, ctx),
            "ottok_reconcile" => self.run_reconcile(args, inner_budget_bytes, ctx),
            "ottok_log_analyze" => self.run_log_analyze(args, inner_budget_bytes, ctx),
            _ => Err(ToolExecutionError::Domain {
                code: "UNKNOWN_TOOL".to_string(),
                message: format!("未实现的 MCP 工具: {name}"),
            }),
        }
    }

    fn run_sniff(&self, args: &Map<String, Value>) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let canonical = self.validate_file_path(raw_path)?;

        let mut raw_res =
            sniff_file(&canonical).map_err(|e| self.map_inspect_error(e, &[raw_path]))?;

        // 纵深防御：若自动嗅探到的配对 .chk 或数据文件逃逸出路径围栏或为特殊文件，不暴露其存在性。
        if let Some(ref paired_chk) = raw_res.paired_chk_path {
            if self.jail.validate_file(Path::new(paired_chk)).is_err() {
                raw_res.paired_chk_path = None;
            }
        }
        if let Some(ref paired_data) = raw_res.paired_data_path {
            if self.jail.validate_file(Path::new(paired_data)).is_err() {
                raw_res.paired_data_path = None;
            }
        }

        let (sanitized, budget, redaction_count) = sanitize_sniff_result(&raw_res, self.data_level);
        pack_envelope(
            "ottok_sniff",
            self.data_level,
            redaction_count,
            budget,
            None,
            None,
            sanitized,
        )
    }

    fn run_inspect(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let canonical = self.validate_file_path(raw_path)?;

        let delimiter = optional_char(args, "delimiter")?;
        let csv_quoted = optional_bool(args, "csvQuoted")?.unwrap_or(true);
        let fixed_byte_width = optional_usize_range(args, "fixedByteWidth", 1, usize::MAX)?;
        let max_issues = optional_usize_range(args, "maxIssues", 1, 200)?.unwrap_or(50);
        let skip_header_lines = optional_u64_min(args, "skipHeaderLines", 0)?.unwrap_or(0);
        let skip_footer_lines =
            optional_usize_range(args, "skipFooterLines", 0, MAX_SKIP_FOOTER_LINES)?.unwrap_or(0);

        let opts = FileInspectOptions {
            delimiter,
            csv_quoted,
            fixed_byte_width,
            max_issues: Some(max_issues),
            skip_header_lines,
            skip_footer_lines,
        };

        let (report, _index) =
            inspect_file_with_progress(&canonical, &opts, Some(ctx.cancel), ctx.on_progress)
                .map_err(|e| self.map_inspect_error(e, &[raw_path]))?;

        let (sanitized, budget, redaction_count) =
            sanitize_inspect_report(&report, self.data_level, inner_budget_bytes);
        pack_envelope(
            "ottok_inspect",
            self.data_level,
            redaction_count,
            budget,
            None,
            None,
            sanitized,
        )
    }

    fn run_inspect_dir(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let canonical_dir = self.validate_dir_path(raw_path)?;

        let defaults = DirectoryInspectOptions::default();
        let delimiter = optional_char(args, "delimiter")?;
        let max_files =
            optional_usize_range(args, "maxFiles", 1, 500)?.unwrap_or(defaults.max_files);
        let max_total_bytes = optional_u64_min(args, "maxTotalBytes", 1)?
            .unwrap_or(defaults.max_total_bytes)
            .min(MAX_DIR_SCAN_BYTES);
        let max_duration_ms = optional_u64_min(args, "maxDurationMs", MIN_TOOL_DURATION_MS)?
            .unwrap_or(defaults.max_duration_ms)
            .clamp(MIN_TOOL_DURATION_MS, MAX_TOOL_DURATION_MS);

        let opts = DirectoryInspectOptions {
            delimiter,
            max_files,
            max_total_bytes,
            max_duration_ms,
        };

        let bounded = inspect_directory_bounded(
            &canonical_dir,
            &opts,
            |p| self.jail.validate_file(p),
            Some(ctx.cancel),
            ctx.on_progress,
        )
        .map_err(|e| self.map_inspect_error(e, &[raw_path]))?;

        let (sanitized, mut budget, redaction_count) =
            sanitize_directory_inspect_report(&bounded.report, self.data_level, inner_budget_bytes);
        budget.truncated = budget.truncated || bounded.truncated;
        budget.omitted_items = budget.omitted_items.saturating_add(bounded.skipped_files);

        pack_envelope(
            "ottok_inspect_dir",
            self.data_level,
            redaction_count,
            budget,
            bounded.truncation_reason,
            Some(bounded.skipped_files),
            sanitized,
        )
    }

    fn run_profile(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let canonical = self.validate_file_path(raw_path)?;

        let delimiter = optional_char(args, "delimiter")?.unwrap_or(',');
        let csv_quoted = optional_bool(args, "csvQuoted")?.unwrap_or(true);
        let has_header = optional_bool(args, "hasHeader")?.unwrap_or(true);
        let requested_top_k = optional_usize_range(args, "topK", 1, 20)?.unwrap_or(5);
        // Metadata 模式彻底不返回 Top-K，直接传 top_k = 0 走 Core 零 Top-K 分配快路径。
        let top_k = if self.data_level == DataAccessLevel::Metadata {
            0
        } else {
            requested_top_k
        };

        let opts = ProfileOptions {
            delimiter,
            csv_quoted,
            has_header,
            top_k,
        };

        let report =
            profile_file_with_progress(&canonical, &opts, Some(ctx.cancel), ctx.on_progress)
                .map_err(|e| self.map_inspect_error(e, &[raw_path]))?;

        // 含 Raw 模式在内，当 hasHeader=false 时均以 512 KiB 预算探测首行表头提示，确保结构化凭据列在三档等级下均受保护。
        let (header_hint, header_truncated) = if !has_header {
            let (first_line, truncated) = self.peek_first_line(&canonical, ctx.cancel, raw_path)?;
            let keep = truncated
                || first_line
                    .as_deref()
                    .is_some_and(|line| looks_like_header_line(line, delimiter));
            if keep {
                (first_line, truncated)
            } else {
                (None, false)
            }
        } else {
            (None, false)
        };

        let (sanitized, budget, redaction_count) = sanitize_profile_report_with_header_hint(
            &report,
            self.data_level,
            HeaderHint {
                delimiter: Some(delimiter),
                header_line: header_hint.as_deref(),
                header_truncated,
            },
            inner_budget_bytes,
        );
        pack_envelope(
            "ottok_profile",
            self.data_level,
            redaction_count,
            budget,
            None,
            None,
            sanitized,
        )
    }

    fn run_preview(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let canonical = self.validate_file_path(raw_path)?;

        let mode = match optional_string(args, "mode")? {
            None | Some("head") => "head",
            Some("tail") => "tail",
            Some(other) => {
                return Err(invalid_arg(format!(
                    "mode 必须为 'head' 或 'tail'，实际收到 '{other}'"
                )));
            }
        };
        let start_line = optional_u64_min(args, "startLine", 1)?.unwrap_or(1);
        let limit = optional_usize_range(args, "limit", 1, 200)?.unwrap_or(100);
        let req_max_bytes = optional_usize_range(args, "maxBytes", 64, usize::MAX)?;
        let req_max_line_bytes = optional_usize_range(args, "maxLineBytes", 64, usize::MAX)?;
        let delimiter = optional_char(args, "delimiter")?;
        let has_header = optional_bool(args, "hasHeader")?.unwrap_or(true);

        let max_duration_ms = optional_u64_min(args, "maxDurationMs", MIN_TOOL_DURATION_MS)?
            .unwrap_or(DEFAULT_TOOL_DURATION_MS)
            .clamp(MIN_TOOL_DURATION_MS, MAX_TOOL_DURATION_MS);

        let server_max = ReadBudget {
            max_lines: 200,
            max_bytes: inner_budget_bytes.clamp(64, 64 * 1024),
            max_line_bytes: inner_budget_bytes.clamp(64, 4096),
            max_duration_ms: MAX_TOOL_DURATION_MS,
        };
        let requested = ReadBudget {
            max_lines: limit,
            max_bytes: req_max_bytes.unwrap_or(server_max.max_bytes),
            max_line_bytes: req_max_line_bytes.unwrap_or(server_max.max_line_bytes),
            max_duration_ms,
        };
        let read_budget = requested.clamped(server_max);

        let preview = if mode == "tail" {
            preview_tail_budgeted(&canonical, &read_budget, Some(ctx.cancel))
                .map_err(|e| self.map_inspect_error(e, &[raw_path]))?
        } else {
            preview_lines_budgeted(&canonical, start_line, &read_budget, Some(ctx.cancel))
                .map_err(|e| self.map_inspect_error(e, &[raw_path]))?
        };

        // 在 Masked 与 Raw 模式下均以 512 KiB 预算探测完整首行表头并传递 `header_truncated`（fail-closed）：
        // 1. 覆盖 1,025+ 列超宽表头（避免 4 KiB 预览行截断导致尾部凭据列漏检）；
        // 2. Masked 模式保护全部敏感 PII 列与凭据列，Raw 模式强制保护结构化凭据列（password/api_key/secret/token 等）；
        // 3. 即使调用方传入 `hasHeader: false`，也偷看首行防止绕过列级凭据/PII 脱敏；
        // 4. 在 `mode == "tail"` 且文件短到完整命中首行（`start_line == Some(1)`）时保留首行表头可读。
        let (effective_delimiter, header_line, header_truncated, first_line_is_header) =
            if self.data_level != DataAccessLevel::Metadata {
                let (first_line_peek, peek_truncated) =
                    self.peek_first_line(&canonical, ctx.cancel, raw_path)?;
                let detected_delim = delimiter.or_else(|| {
                    first_line_peek
                        .as_deref()
                        .and_then(infer_sensitive_header_delimiter)
                });
                let peek_has_sensitive_header = first_line_peek
                    .as_deref()
                    .zip(detected_delim)
                    .is_some_and(|(line, d)| line_has_sensitive_header(line, d));

                if has_header {
                    if mode == "head" && start_line == 1 {
                        (detected_delim, first_line_peek, peek_truncated, true)
                    } else if mode == "tail" {
                        let tail_starts_at_header = preview.start_line == Some(1);
                        (
                            detected_delim,
                            first_line_peek,
                            peek_truncated,
                            tail_starts_at_header,
                        )
                    } else {
                        (detected_delim, first_line_peek, peek_truncated, false)
                    }
                } else if peek_has_sensitive_header || peek_truncated {
                    // 阻断 hasHeader=false 绕过：仍按首行表头（及超长截断 fail-closed）对所有行执行列脱敏。
                    (detected_delim, first_line_peek, peek_truncated, false)
                } else {
                    (detected_delim, None, false, false)
                }
            } else {
                (
                    delimiter,
                    None,
                    false,
                    has_header && mode == "head" && start_line == 1,
                )
            };

        let (sanitized, mut budget, redaction_count) = sanitize_preview_with_header_hint(
            &preview,
            self.data_level,
            HeaderHint {
                delimiter: effective_delimiter,
                header_line: header_line.as_deref(),
                header_truncated,
            },
            first_line_is_header,
            inner_budget_bytes,
        );
        budget.truncated = budget.truncated || sanitized.truncated;
        let truncation_reason = sanitized.truncation_reason.clone();

        pack_envelope(
            "ottok_preview",
            self.data_level,
            redaction_count,
            budget,
            truncation_reason,
            None,
            sanitized,
        )
    }

    fn run_search(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let canonical = self.validate_file_path(raw_path)?;

        let query = required_string(args, "query")?;
        if query.is_empty() {
            return Err(invalid_arg("query 不能为空"));
        }
        let case_sensitive = optional_bool(args, "caseSensitive")?.unwrap_or(false);
        let column_index = optional_usize_range(args, "columnIndex", 0, usize::MAX)?;
        let delimiter = optional_char(args, "delimiter")?;
        let csv_quoted = optional_bool(args, "csvQuoted")?.unwrap_or(true);
        let max_matches = optional_usize_range(args, "maxMatches", 1, 200)?.unwrap_or(100);

        // 安全红线：MCP 搜索强制锁死 export_path = None，严禁任何写盘导出。
        let opts = FileSearchOptions {
            query: query.to_string(),
            case_sensitive,
            column_index,
            delimiter,
            csv_quoted,
            max_matches: Some(max_matches),
            export_path: None,
        };

        let report =
            search_file_with_progress(&canonical, &opts, Some(ctx.cancel), ctx.on_progress)
                .map_err(|e| self.map_inspect_error(e, &[raw_path]))?;

        // Masked 与 Raw 模式均以 512 KiB 预算探测首行表头并透传 header_truncated，确保超宽表头凭据列在 Raw 下也强制擦除。
        let (eff_delim, header_hint, header_truncated) = if self.data_level
            != DataAccessLevel::Metadata
        {
            let (first_line, truncated) = self.peek_first_line(&canonical, ctx.cancel, raw_path)?;
            let d = delimiter.or_else(|| first_line.as_deref().and_then(infer_header_delimiter));
            let keep = truncated
                || first_line
                    .as_deref()
                    .zip(d)
                    .is_some_and(|(line, ch)| looks_like_header_line(line, ch));
            if keep {
                (d, first_line, truncated)
            } else {
                (d, None, false)
            }
        } else {
            (delimiter, None, false)
        };

        let (sanitized, budget, redaction_count) = sanitize_search_report_with_header_hint(
            &report,
            self.data_level,
            HeaderHint {
                delimiter: eff_delim,
                header_line: header_hint.as_deref(),
                header_truncated,
            },
            inner_budget_bytes,
        );
        pack_envelope(
            "ottok_search",
            self.data_level,
            redaction_count,
            budget,
            None,
            None,
            sanitized,
        )
    }

    fn run_chk_verify(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let raw_chk_path = optional_string(args, "chkPath")?;

        // 1. 强校验数据文件路径（拒绝特殊文件、目录与越界软链）。
        let canonical_data = self.validate_file_path(raw_path)?;

        // 2. 强校验显式 chkPath 或隐式配对 `<path>.chk`（同样必须落在 PathJail 授权树内）。
        let canonical_chk = match raw_chk_path {
            Some(chk_raw) => self.validate_file_path(chk_raw)?,
            None => {
                let raw_paired = default_chk_path(Path::new(raw_path));
                let raw_paired_str = raw_paired.to_string_lossy();
                self.validate_path_buf(&raw_paired, &[raw_path, raw_paired_str.as_ref()])?
            }
        };

        let mut known_paths = vec![raw_path];
        if let Some(chk_raw) = raw_chk_path {
            known_paths.push(chk_raw);
        }

        let result = verify_chk_file_with_progress(
            &canonical_data,
            Some(&canonical_chk),
            Some(ctx.cancel),
            ctx.on_progress,
        )
        .map_err(|e| self.map_sidecar_error(e, &known_paths))?;

        let (sanitized, budget, redaction_count) =
            sanitize_chk_verify_result(&result, self.data_level, inner_budget_bytes);
        pack_envelope(
            "ottok_chk_verify",
            self.data_level,
            redaction_count,
            budget,
            None,
            None,
            sanitized,
        )
    }

    fn run_chk_verify_dir(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let canonical_dir = self.validate_dir_path(raw_path)?;

        let defaults = DirectoryChkOptions::default();
        let max_files =
            optional_usize_range(args, "maxFiles", 1, 500)?.unwrap_or(defaults.max_files);
        let max_total_bytes = optional_u64_min(args, "maxTotalBytes", 1)?
            .unwrap_or(defaults.max_total_bytes)
            .min(MAX_DIR_SCAN_BYTES);
        let max_duration_ms = optional_u64_min(args, "maxDurationMs", MIN_TOOL_DURATION_MS)?
            .unwrap_or(defaults.max_duration_ms)
            .clamp(MIN_TOOL_DURATION_MS, MAX_TOOL_DURATION_MS);

        let opts = DirectoryChkOptions {
            max_files,
            max_total_bytes,
            max_duration_ms,
        };

        let bounded = verify_directory_chk_bounded(
            &canonical_dir,
            &opts,
            |p| self.jail.validate_file(p),
            Some(ctx.cancel),
            ctx.on_progress,
        )
        .map_err(|e| self.map_sidecar_error(e, &[raw_path]))?;

        let (sanitized, mut budget, redaction_count) =
            sanitize_directory_chk_report(&bounded.report, self.data_level, inner_budget_bytes);
        budget.truncated = budget.truncated || bounded.truncated;
        budget.omitted_items = budget.omitted_items.saturating_add(bounded.skipped_files);

        pack_envelope(
            "ottok_chk_verify_dir",
            self.data_level,
            redaction_count,
            budget,
            bounded.truncation_reason,
            Some(bounded.skipped_files),
            sanitized,
        )
    }

    fn run_reconcile(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_left = required_string(args, "leftPath")?;
        let raw_right = required_string(args, "rightPath")?;
        let canonical_left = self.validate_file_path(raw_left)?;
        let canonical_right = self.validate_file_path(raw_right)?;

        let delimiter = optional_char(args, "delimiter")?.unwrap_or(',');
        let csv_quoted = optional_bool(args, "csvQuoted")?.unwrap_or(true);
        let key_column = optional_usize_range(args, "keyColumn", 0, usize::MAX)?;
        let key_columns = optional_usize_vec(args, "keyColumns")?;
        let ignore_columns = optional_usize_vec(args, "ignoreColumns")?;
        let amount_column = optional_usize_range(args, "amountColumn", 0, usize::MAX)?;
        let amount_tolerance = optional_string(args, "amountTolerance")?.map(str::to_string);
        let skip_header = optional_bool(args, "skipHeader")?.unwrap_or(true);
        let max_diffs = optional_usize_range(args, "maxDiffs", 1, 200)?.unwrap_or(100);

        let effective_key_cols = if !key_columns.is_empty() {
            key_columns.clone()
        } else if let Some(k) = key_column {
            vec![k]
        } else {
            Vec::new()
        };

        // 安全红线：MCP 对账强制锁死 export_diff_path = None；超内存临时分桶由 Core RAII Drop 自动回收。
        let opts = ReconcileOptions {
            delimiter: Some(delimiter),
            csv_quoted,
            key_column,
            key_columns,
            ignore_columns,
            amount_column,
            amount_tolerance,
            skip_header,
            max_diffs: Some(max_diffs),
            max_keys: None,
            export_diff_path: None,
        };

        let report = reconcile_files_with_progress(
            &canonical_left,
            &canonical_right,
            &opts,
            Some(ctx.cancel),
            ctx.on_progress,
        )
        .map_err(|e| self.map_inspect_error(e, &[raw_left, raw_right]))?;

        // Masked 与 Raw 模式均以 512 KiB 预算探测首行表头并透传 header_truncated，确保超宽表头对账差异中的凭据列强制擦除。
        let (header_hint, header_truncated) = if self.data_level != DataAccessLevel::Metadata {
            let (left_first, left_trunc) =
                self.peek_first_line(&canonical_left, ctx.cancel, raw_left)?;
            let (candidate, truncated) = if left_first.is_some() {
                (left_first, left_trunc)
            } else {
                self.peek_first_line(&canonical_right, ctx.cancel, raw_right)?
            };
            let keep = truncated
                || candidate
                    .as_deref()
                    .is_some_and(|line| looks_like_header_line(line, delimiter));
            if keep {
                (candidate, truncated)
            } else {
                (None, false)
            }
        } else {
            (None, false)
        };

        let (sanitized, budget, redaction_count) = sanitize_reconcile_report_with_header_hint(
            &report,
            self.data_level,
            &effective_key_cols,
            HeaderHint {
                delimiter: Some(delimiter),
                header_line: header_hint.as_deref(),
                header_truncated,
            },
            inner_budget_bytes,
        );
        pack_envelope(
            "ottok_reconcile",
            self.data_level,
            redaction_count,
            budget,
            None,
            None,
            sanitized,
        )
    }

    fn run_log_analyze(
        &self,
        args: &Map<String, Value>,
        inner_budget_bytes: usize,
        ctx: ToolContext<'_>,
    ) -> Result<Value, ToolExecutionError> {
        let raw_path = required_string(args, "path")?;
        let canonical = self.validate_file_path(raw_path)?;

        let top_n = optional_usize_range(args, "topN", 1, 50)?.unwrap_or(20);
        let max_buckets = optional_usize_range(args, "maxBuckets", 1, 1440)?.unwrap_or(120);

        let opts = LogAnalyzeOptions { top_n, max_buckets };

        let report =
            analyze_log_with_progress(&canonical, &opts, Some(ctx.cancel), ctx.on_progress)
                .map_err(|e| self.map_inspect_error(e, &[raw_path]))?;

        let (sanitized, budget, redaction_count) =
            sanitize_log_analyze_report(&report, self.data_level, inner_budget_bytes);
        pack_envelope(
            "ottok_log_analyze",
            self.data_level,
            redaction_count,
            budget,
            None,
            None,
            sanitized,
        )
    }

    /// 以 512 KiB 预算流式读取首行表头并返回 `(首行文本, 首行是否因超出预算被截断)`。
    fn peek_first_line(
        &self,
        canonical: &Path,
        cancel: &AtomicBool,
        raw_path: &str,
    ) -> Result<(Option<String>, bool), ToolExecutionError> {
        let header_budget = ReadBudget {
            max_lines: 1,
            max_bytes: HEADER_PEEK_MAX_BYTES,
            max_line_bytes: HEADER_PEEK_MAX_BYTES,
            max_duration_ms: 2_000,
        };
        let header_preview = preview_lines_budgeted(canonical, 1, &header_budget, Some(cancel))
            .map_err(|e| self.map_inspect_error(e, &[raw_path]))?;
        let line_truncated = header_preview.truncated_lines > 0
            || matches!(
                header_preview.truncation_reason.as_deref(),
                Some("MAX_LINE_BYTES_REACHED" | "MAX_BYTES_REACHED" | "MAX_DURATION_REACHED")
            );
        Ok((header_preview.lines.into_iter().next(), line_truncated))
    }

    fn validate_file_path(&self, raw_path: &str) -> Result<PathBuf, ToolExecutionError> {
        self.validate_path_buf(Path::new(raw_path), &[raw_path])
    }

    fn validate_path_buf(
        &self,
        path: &Path,
        raw_paths: &[&str],
    ) -> Result<PathBuf, ToolExecutionError> {
        self.jail
            .validate_file(path)
            .map_err(|e| self.map_path_error(e, raw_paths))
    }

    fn validate_dir_path(&self, raw_path: &str) -> Result<PathBuf, ToolExecutionError> {
        self.jail
            .validate_dir(Path::new(raw_path))
            .map_err(|e| self.map_path_error(e, &[raw_path]))
    }

    /// 彻底清洗错误消息中的宿主机绝对路径（含带空格路径）与凭据。
    fn sanitize_error_message(&self, msg: &str, raw_paths: &[&str]) -> String {
        let mut known_paths: Vec<String> = Vec::new();
        for &p in raw_paths {
            if !p.is_empty() {
                known_paths.push(p.to_string());
                if let Some(parent) = Path::new(p).parent() {
                    let ps = parent.to_string_lossy();
                    if !ps.is_empty() && ps != "/" && ps != "\\" {
                        known_paths.push(ps.into_owned());
                    }
                }
            }
        }
        for dir in self.jail.allowed_dirs() {
            let ds = dir.to_string_lossy();
            if !ds.is_empty() && ds != "/" && ds != "\\" {
                known_paths.push(ds.into_owned());
            }
        }
        let path_refs: Vec<&Path> = known_paths.iter().map(Path::new).collect();
        let (core_stripped, _) = strip_known_paths_in_text(msg, &path_refs);
        let stripped = strip_paths_in_message(&core_stripped, &known_paths);
        let (clean, _) = redact_secrets(&stripped);
        clean
    }

    /// 将路径围栏错误转为安全脱敏的领域错误（不回传宿主绝对目录路径）。
    fn map_path_error(&self, err: InspectError, raw_paths: &[&str]) -> ToolExecutionError {
        match err {
            InspectError::Cancelled => ToolExecutionError::Cancelled,
            InspectError::InvalidOption(msg) => {
                let code = if msg.contains("特殊文件")
                    || msg.contains("FIFO")
                    || msg.contains("设备")
                    || msg.contains("套接字")
                {
                    "SPECIAL_FILE_REJECTED"
                } else {
                    "PATH_DENIED"
                };
                ToolExecutionError::Domain {
                    code: code.to_string(),
                    message: self.sanitize_error_message(&msg, raw_paths),
                }
            }
            InspectError::Io { path, source } => {
                let label = sanitize_file_label(&path);
                let src_clean = self.sanitize_error_message(&source.to_string(), raw_paths);
                ToolExecutionError::Domain {
                    code: "IO_ERROR".to_string(),
                    message: format!("无法访问路径 '{label}': {src_clean}"),
                }
            }
        }
    }

    fn map_inspect_error(&self, err: InspectError, raw_paths: &[&str]) -> ToolExecutionError {
        match err {
            InspectError::Cancelled => ToolExecutionError::Cancelled,
            InspectError::InvalidOption(msg) => ToolExecutionError::Domain {
                code: "INVALID_OPTION".to_string(),
                message: self.sanitize_error_message(&msg, raw_paths),
            },
            InspectError::Io { path, source } => {
                let label = sanitize_file_label(&path);
                let src_clean = self.sanitize_error_message(&source.to_string(), raw_paths);
                ToolExecutionError::Domain {
                    code: "IO_ERROR".to_string(),
                    message: format!("读取文件 '{label}' 失败: {src_clean}"),
                }
            }
        }
    }

    fn map_sidecar_error(&self, err: SidecarError, raw_paths: &[&str]) -> ToolExecutionError {
        match err {
            SidecarError::Inspect(inner) => self.map_inspect_error(inner, raw_paths),
            SidecarError::Io { path, source } => {
                let label = sanitize_file_label(&path);
                let src_clean = self.sanitize_error_message(&source.to_string(), raw_paths);
                ToolExecutionError::Domain {
                    code: "SIDECAR_IO_ERROR".to_string(),
                    message: format!("读取 .chk 清单 '{label}' 失败: {src_clean}"),
                }
            }
            SidecarError::InvalidFormat(msg) => ToolExecutionError::Domain {
                code: "SIDECAR_INVALID_FORMAT".to_string(),
                message: self.sanitize_error_message(&msg, raw_paths),
            },
            SidecarError::SecurityViolation(msg) => ToolExecutionError::Domain {
                code: "SIDECAR_SECURITY_VIOLATION".to_string(),
                message: self.sanitize_error_message(&msg, raw_paths),
            },
        }
    }
}

fn infer_sensitive_header_delimiter(line: &str) -> Option<char> {
    HEADER_SNIFF_DELIMITERS
        .iter()
        .find(|&&delim| line_has_sensitive_header(line, delim))
        .copied()
}

fn infer_header_delimiter(line: &str) -> Option<char> {
    infer_sensitive_header_delimiter(line).or_else(|| {
        HEADER_SNIFF_DELIMITERS
            .iter()
            .find(|&&delim| looks_like_header_line(line, delim))
            .copied()
    })
}

/// 零 `Vec<String>` 分配流式探测首行是否包含至少 2 列且存在任一敏感 PII 或凭据表头。
fn line_has_sensitive_header(line: &str, delimiter: char) -> bool {
    let mut field_count = 0usize;
    let mut has_sensitive = false;
    for_each_delimited_field(line, delimiter, true, |_idx, cell| {
        field_count += 1;
        if !has_sensitive
            && (is_credential_header(cell) || detect_header_mask_strategy(cell).is_some())
        {
            has_sensitive = true;
        }
    });
    field_count >= 2 && has_sensitive
}

fn to_core_data_level(arg: McpDataLevelArg) -> DataAccessLevel {
    match arg {
        McpDataLevelArg::Metadata => DataAccessLevel::Metadata,
        McpDataLevelArg::Masked => DataAccessLevel::Masked,
        McpDataLevelArg::Raw => DataAccessLevel::Raw,
    }
}

fn pack_envelope<T: Serialize>(
    tool: &str,
    data_level: DataAccessLevel,
    redaction_count: usize,
    budget: BudgetMeta,
    truncation_reason: Option<String>,
    skipped_files: Option<usize>,
    data: T,
) -> Result<Value, ToolExecutionError> {
    let envelope = McpToolEnvelope {
        tool: tool.to_string(),
        data_level,
        redaction_count,
        budget,
        truncation_reason,
        skipped_files,
        data,
    };
    serde_json::to_value(envelope).map_err(|err| ToolExecutionError::Domain {
        code: "SERIALIZATION_ERROR".to_string(),
        message: format!("工具输出序列化失败: {err}"),
    })
}

fn validate_allowed_keys(
    spec: &ToolSpec,
    args: &Map<String, Value>,
) -> Result<(), ToolExecutionError> {
    let allowed: HashSet<&str> = spec
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|props| props.keys().map(String::as_str).collect())
        .unwrap_or_default();

    for key in args.keys() {
        if !allowed.contains(key.as_str()) {
            return Err(invalid_arg(format!(
                "工具 '{}' 不接受未知参数 '{}'",
                spec.name, key
            )));
        }
    }
    Ok(())
}

fn required_string<'a>(
    args: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, ToolExecutionError> {
    match args.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.as_str()),
        Some(Value::String(_)) => Err(invalid_arg(format!("参数 '{key}' 不能为空"))),
        Some(_) => Err(invalid_arg(format!("参数 '{key}' 必须为字符串"))),
        None => Err(invalid_arg(format!("缺少必填参数 '{key}'"))),
    }
}

fn optional_string<'a>(
    args: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a str>, ToolExecutionError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(invalid_arg(format!("参数 '{key}' 必须为字符串"))),
    }
}

fn optional_char(args: &Map<String, Value>, key: &str) -> Result<Option<char>, ToolExecutionError> {
    let Some(s) = optional_string(args, key)? else {
        return Ok(None);
    };
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => Ok(Some(ch)),
        _ => Err(invalid_arg(format!("参数 '{key}' 必须为单个字符"))),
    }
}

fn optional_bool(args: &Map<String, Value>, key: &str) -> Result<Option<bool>, ToolExecutionError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(invalid_arg(format!("参数 '{key}' 必须为布尔值"))),
    }
}

fn optional_u64_min(
    args: &Map<String, Value>,
    key: &str,
    min: u64,
) -> Result<Option<u64>, ToolExecutionError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let Some(n) = v.as_u64() else {
                return Err(invalid_arg(format!("参数 '{key}' 必须为非负整数")));
            };
            if n < min {
                return Err(invalid_arg(format!("参数 '{key}' 不能小于 {min}")));
            }
            Ok(Some(n))
        }
    }
}

fn optional_usize_range(
    args: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<Option<usize>, ToolExecutionError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let Some(n) = v.as_u64() else {
                return Err(invalid_arg(format!("参数 '{key}' 必须为非负整数")));
            };
            let Ok(val) = usize::try_from(n) else {
                return Err(invalid_arg(format!("参数 '{key}' 超出平台范围")));
            };
            if val < min || val > max {
                return Err(invalid_arg(format!(
                    "参数 '{key}' 必须在 [{min}, {max}] 范围内"
                )));
            }
            Ok(Some(val))
        }
    }
}

fn optional_usize_vec(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Vec<usize>, ToolExecutionError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Some(n) = item.as_u64() else {
                    return Err(invalid_arg(format!("参数 '{key}' 数组元素必须为非负整数")));
                };
                let Ok(val) = usize::try_from(n) else {
                    return Err(invalid_arg(format!("参数 '{key}' 数组元素超出范围")));
                };
                out.push(val);
            }
            Ok(out)
        }
        Some(_) => Err(invalid_arg(format!("参数 '{key}' 必须为整数数组"))),
    }
}

fn invalid_arg(message: impl Into<String>) -> ToolExecutionError {
    ToolExecutionError::Domain {
        code: "INVALID_ARGUMENTS".to_string(),
        message: message.into(),
    }
}

/// 剥离错误消息中所有绝对路径（包含带空格的 POSIX/Windows 目录路径），仅保留末级文件名。
fn strip_paths_in_message(msg: &str, known_paths: &[String]) -> String {
    let mut current = msg.to_string();

    // 1. 优先按最长优先顺序替换已知路径及授权目录前缀（完整覆盖任意带空格目录名）。
    let mut sorted: Vec<&str> = known_paths
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    sorted.sort_by_key(|b| std::cmp::Reverse(b.len()));
    sorted.dedup();

    for candidate in sorted {
        let with_slash = format!("{candidate}/");
        if current.contains(&with_slash) {
            current = current.replace(&with_slash, "");
        }
        let with_backslash = format!("{candidate}\\");
        if current.contains(&with_backslash) {
            current = current.replace(&with_backslash, "");
        }
        if current.contains(candidate) {
            let label = sanitize_file_label(candidate);
            current = current.replace(candidate, &label);
        }
    }

    // 2. 兜底扫描剩余任意绝对路径（支持目录名含空格，且不误伤 `"metadata / masked / raw"` 等文案斜杠）。
    strip_remaining_abs_paths(&current)
}

fn strip_remaining_abs_paths(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < bytes.len() {
        let prev_ok = i == 0
            || matches!(
                bytes[i - 1],
                b' ' | b'\t' | b'\n' | b'\r' | b':' | b'\'' | b'"' | b'(' | b'[' | b'='
            )
            || input[..i].ends_with('：')
            || input[..i].ends_with('（');

        let is_posix_start = prev_ok
            && bytes[i] == b'/'
            && i + 1 < bytes.len()
            && !bytes[i + 1].is_ascii_whitespace()
            && bytes[i + 1] != b'/';
        let is_win_ext_start = prev_ok && input[i..].starts_with("\\\\?\\");
        let is_win_drive_start = prev_ok
            && i + 3 <= bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/');

        if is_posix_start || is_win_ext_start || is_win_drive_start {
            let span_end = find_abs_path_span_end(input, i, is_posix_start);
            let raw_span = &input[i..span_end];
            let trimmed_span = raw_span.trim_end();
            let trailing_ws = &raw_span[trimmed_span.len()..];

            let has_inner_sep = if is_posix_start {
                trimmed_span.len() > 1 && trimmed_span[1..].contains('/')
            } else {
                trimmed_span.contains('\\') || trimmed_span.contains('/')
            };

            if has_inner_sep {
                out.push_str(&sanitize_file_label(trimmed_span));
                out.push_str(trailing_ws);
                i = span_end;
                continue;
            }
        }

        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

fn find_abs_path_span_end(input: &str, start: usize, is_posix: bool) -> usize {
    let bytes = input.as_bytes();
    let mut j = start;
    // Windows 盘符 `C:\` 跳过首个冒号
    if !is_posix && start + 2 <= bytes.len() && bytes[start + 1] == b':' {
        j = start + 2;
    }

    while j < bytes.len() {
        let rest = &input[j..];
        if rest.starts_with('\n')
            || rest.starts_with('\r')
            || rest.starts_with('\'')
            || rest.starts_with('"')
            || rest.starts_with(')')
            || rest.starts_with(']')
            || rest.starts_with(',')
            || rest.starts_with(';')
            || rest.starts_with('）')
            || rest.starts_with('：')
            || rest.starts_with(" / ")
        {
            break;
        }
        // `:` 后跟空白或处于行尾通常是错误描述分隔符，而非文件名组成部分。
        if bytes[j] == b':' && (j + 1 == bytes.len() || bytes[j + 1].is_ascii_whitespace()) {
            break;
        }
        if let Some(ch) = rest.chars().next() {
            j += ch.len_utf8();
        } else {
            break;
        }
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_paths_in_message_handles_spaces_without_corrupting_prose() {
        let msg1 = "路径越权：目标文件不在授权目录范围内: /tmp/outside secret dir/secret.csv";
        let out1 = strip_paths_in_message(msg1, &["/tmp/outside secret dir/secret.csv".into()]);
        assert_eq!(out1, "路径越权：目标文件不在授权目录范围内: secret.csv");
        assert!(!out1.contains("outside secret dir"));

        let msg2 =
            "单行超过上限: /private/var/folders/ab/allow dir space/over16m.csv: line too long";
        let out2 = strip_paths_in_message(msg2, &[]);
        assert_eq!(out2, "单行超过上限: over16m.csv: line too long");
        assert!(!out2.contains("allow dir space"));

        let msg3 = "读取失败 C:\\Users\\Alice Smith\\batch files\\data.csv: access denied";
        let out3 = strip_paths_in_message(msg3, &[]);
        assert_eq!(out3, "读取失败 data.csv: access denied");
        assert!(!out3.contains("Alice Smith"));

        let prose = "仅支持 metadata / masked / raw 三种等级";
        assert_eq!(strip_paths_in_message(prose, &[]), prose);
    }
}
