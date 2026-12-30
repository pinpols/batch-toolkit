//! 工具元信息注册表、访问权限分级、数据暴露等级与流式读取预算定义。
//! 作为 `ottok mcp` 与未来可选桌面辅助共用的单一权威契约源。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// 工具副作用与权限等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ToolAccessLevel {
    /// 纯只读流式分析：不创建任何临时文件或用户可见输出文件。
    ReadOnly,
    /// 只读分析但可能使用受控临时分桶（如超大文件外排对账），不产生业务输出文件。
    ReadWithScratch,
    /// 创建新衍生输出文件（如清洗、转码、分片、脱敏、生成 `.chk`）。
    CreateOutput,
    /// 修改已有文件或编排多步变更（如批量重命名、执行 Recipe）。
    Mutating,
}

impl ToolAccessLevel {
    /// 当前等级是否允许通过只读分析型 MCP 通道暴露。
    pub fn is_mcp_analysis_allowed(self) -> bool {
        matches!(self, Self::ReadOnly | Self::ReadWithScratch)
    }
}

/// 工具输入/输出产物类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ArtifactKind {
    None,
    File,
    Directory,
    FileSet,
    ManifestSet,
    Report,
}

/// 数据访问与脱敏暴露等级。
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DataAccessLevel {
    /// 仅返回结构统计与摘要元数据，剥离全部样本行、异常详情片段、Top-K 值、差异值与日志堆栈。
    Metadata,
    /// 默认等级：返回经统一 PII 与密钥脱敏器处理后的样本、异常片段、Top-K 与差异摘要。
    #[default]
    Masked,
    /// 允许返回非密钥原始数据（仍强制擦除 Bearer/JWT/API Key/密码等凭据，并受字节预算约束）。
    Raw,
}

impl DataAccessLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Metadata => "metadata",
            Self::Masked => "masked",
            Self::Raw => "raw",
        }
    }
}

impl fmt::Display for DataAccessLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DataAccessLevel {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "metadata" => Ok(Self::Metadata),
            "masked" => Ok(Self::Masked),
            "raw" => Ok(Self::Raw),
            other => Err(format!(
                "无效的数据访问等级 '{other}'（仅支持 metadata / masked / raw）"
            )),
        }
    }
}

/// 流式读取预算（在读取阶段实时执行，杜绝先整段读入再截断导致的 OOM）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadBudget {
    /// 最大返回行数（默认 100）。
    pub max_lines: usize,
    /// 最大累计返回字节数（默认 64 KiB）。
    pub max_bytes: usize,
    /// 单行最大保留字节数（默认 4096 B，超出部分在流式读取时直接丢弃不进堆）。
    pub max_line_bytes: usize,
    /// 单次读取超时上限毫秒数（默认 30_000 ms）。
    pub max_duration_ms: u64,
}

impl Default for ReadBudget {
    fn default() -> Self {
        Self {
            max_lines: 100,
            max_bytes: 64 * 1024,
            max_line_bytes: 4096,
            max_duration_ms: 30_000,
        }
    }
}

impl ReadBudget {
    /// 将请求预算收敛到服务端硬上限以内（最小保证 1 行 / 64 B）。
    pub fn clamped(self, max_allowed: Self) -> Self {
        Self {
            max_lines: self.max_lines.clamp(1, max_allowed.max_lines.max(1)),
            max_bytes: self.max_bytes.clamp(64, max_allowed.max_bytes.max(64)),
            max_line_bytes: self
                .max_line_bytes
                .clamp(64, max_allowed.max_line_bytes.max(64)),
            max_duration_ms: self
                .max_duration_ms
                .clamp(100, max_allowed.max_duration_ms.max(100)),
        }
    }
}

/// 工具响应附带的预算与裁剪元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetMeta {
    pub truncated: bool,
    pub returned_bytes: usize,
    pub returned_lines: usize,
    pub omitted_items: usize,
    pub data_level: DataAccessLevel,
}

/// 工具注册规格描述（同时驱动 MCP `tools/list` Schema 与参数边界校验）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub access_level: ToolAccessLevel,
    pub input_artifact: ArtifactKind,
    pub output_artifact: ArtifactKind,
    pub input_schema: Value,
    pub default_budget: Option<ReadBudget>,
}

/// 为 MCP 分析工具 Schema 统一注入 `maxDurationMs`（`100..=60_000`）超时参数，保持全工具契约一致。
fn with_max_duration_ms(mut schema: Value) -> Value {
    if let Some(props) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert(
            "maxDurationMs".to_string(),
            json!({
                "type": "integer",
                "minimum": 100,
                "maximum": 60000,
                "description": "可选单次执行超时上限（毫秒，范围 100~60000）"
            }),
        );
    }
    schema
}

/// 返回 Core 注册的全部工具（含 10 个分析工具与 7 个写盘/变更核心工具，共 17 个）。
pub fn all_tools() -> Vec<ToolSpec> {
    let default_read_budget = Some(ReadBudget::default());

    let mut tools = vec![
        // ================= 10 个只读/受控临时空间分析工具（MCP 可暴露） =================
        ToolSpec {
            name: "ottok_sniff".to_string(),
            description: "毫秒级嗅探文件头部（最多 64 KiB），推断字符集、BOM、换行符、分隔符、定长字节宽与配对 .chk 状态。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待嗅探的本地文件路径" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_inspect".to_string(),
            description: "单趟流式预检大文件，计算 SHA-256、行数、空行、换行符、UTF-8 合法性与列数/定长格式异常。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待预检文件路径" },
                    "delimiter": { "type": "string", "minLength": 1, "maxLength": 1, "description": "可选列分隔符（单字符）" },
                    "csvQuoted": { "type": "boolean", "description": "是否按 RFC 4180 引号解析，默认 true" },
                    "fixedByteWidth": { "type": "integer", "minimum": 1, "description": "可选定长行字节宽度" },
                    "maxIssues": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回的异常明细条数" },
                    "skipHeaderLines": { "type": "integer", "minimum": 0, "description": "跳过不参与格式校验的表头行数" },
                    "skipFooterLines": { "type": "integer", "minimum": 0, "description": "跳过不参与格式校验的表尾行数" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_inspect_dir".to_string(),
            description: "受预算与路径围栏约束的目录批量文件预检（自动跳过 .chk 与隐藏文件）。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::Directory,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待巡检目录路径" },
                    "delimiter": { "type": "string", "minLength": 1, "maxLength": 1, "description": "可选统一列分隔符" },
                    "maxFiles": { "type": "integer", "minimum": 1, "maximum": 500, "description": "最大扫描文件数" },
                    "maxTotalBytes": { "type": "integer", "minimum": 1, "description": "最大累计扫描字节数" },
                    "maxDurationMs": { "type": "integer", "minimum": 100, "description": "最大扫描时长（毫秒）" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_profile".to_string(),
            description: "单趟流式列级数据画像：统计空值率、字节长度范围、受保护的数值分布及高频 Top-K 值。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待画像文件路径" },
                    "delimiter": { "type": "string", "minLength": 1, "maxLength": 1, "description": "列分隔符，默认 ','" },
                    "csvQuoted": { "type": "boolean", "description": "是否按 RFC 4180 引号解析，默认 true" },
                    "hasHeader": { "type": "boolean", "description": "首行是否为表头，默认 true" },
                    "topK": { "type": "integer", "minimum": 1, "maximum": 20, "description": "每列最多返回的 Top-K 高频值数量" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_preview".to_string(),
            description: "受行数/字节/单行长度预算约束的流式头尾预览，自动识别 UTF-8/GB18030/GBK/UTF-16 编码并按数据等级脱敏。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待预览文件路径" },
                    "mode": { "type": "string", "enum": ["head", "tail"], "description": "预览模式：head（按起始行）或 tail（末尾行），默认 head" },
                    "startLine": { "type": "integer", "minimum": 1, "description": "起始行号（1-based，仅 head 模式有效）" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回行数" },
                    "maxBytes": { "type": "integer", "minimum": 64, "description": "最大返回字节数" },
                    "maxLineBytes": { "type": "integer", "minimum": 64, "description": "单行最大保留字节数" },
                    "delimiter": { "type": "string", "minLength": 1, "maxLength": 1, "description": "可选列分隔符（用于 Masked 模式表头感知列脱敏）" },
                    "hasHeader": { "type": "boolean", "description": "首行是否为表头，默认 true" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_search".to_string(),
            description: "纯只读流式全文件检索（支持按列过滤，强制禁止写出导出文件），返回命中统计与脱敏片段。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待检索文件路径" },
                    "query": { "type": "string", "minLength": 1, "description": "检索关键词" },
                    "caseSensitive": { "type": "boolean", "description": "是否区分大小写，默认 false" },
                    "columnIndex": { "type": "integer", "minimum": 0, "description": "可选列索引（0-based）" },
                    "delimiter": { "type": "string", "minLength": 1, "maxLength": 1, "description": "按列搜索时的列分隔符" },
                    "csvQuoted": { "type": "boolean", "description": "是否按 RFC 4180 引号解析，默认 true" },
                    "maxMatches": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回的命中样例条数" }
                },
                "required": ["path", "query"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_chk_verify".to_string(),
            description: "按 file-sidecar-manifest-v1 契约核验数据文件与伴随 .chk 的 SHA-256、字节数与记录数（拒绝 MD5 与路径穿越）。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待核验数据文件路径" },
                    "chkPath": { "type": "string", "description": "可选显式 .chk 清单文件路径（缺省为 <path>.chk）" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_chk_verify_dir".to_string(),
            description: "受预算与路径围栏约束的目录级 .chk 批量到达完整性核验（验证数据文件与配对 .chk 均在授权范围内）。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::Directory,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待核验目录路径" },
                    "maxFiles": { "type": "integer", "minimum": 1, "maximum": 500, "description": "最大核验文件数" },
                    "maxTotalBytes": { "type": "integer", "minimum": 1, "description": "最大累计核验字节数" },
                    "maxDurationMs": { "type": "integer", "minimum": 100, "description": "最大核验时长（毫秒）" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_reconcile".to_string(),
            description: "双文件流式对账分析（强制禁止导出差异文件，超内存时使用 RAII 自动回收的受控临时分桶），输出匹配与差异统计。".to_string(),
            access_level: ToolAccessLevel::ReadWithScratch,
            input_artifact: ArtifactKind::FileSet,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "leftPath": { "type": "string", "description": "左侧对账文件路径" },
                    "rightPath": { "type": "string", "description": "右侧对账文件路径" },
                    "delimiter": { "type": "string", "minLength": 1, "maxLength": 1, "description": "列分隔符，默认 ','" },
                    "csvQuoted": { "type": "boolean", "description": "是否按 RFC 4180 引号解析，默认 true" },
                    "keyColumn": { "type": "integer", "minimum": 0, "description": "单主键列索引（0-based）" },
                    "keyColumns": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "description": "复合主键列索引列表（优先于 keyColumn）" },
                    "ignoreColumns": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "description": "忽略比对的列索引列表" },
                    "amountColumn": { "type": "integer", "minimum": 0, "description": "金额容差比对列索引" },
                    "amountTolerance": { "type": "string", "description": "允许的绝对金额容差（如 '0.01'）" },
                    "skipHeader": { "type": "boolean", "description": "是否跳过首行表头，默认 true" },
                    "maxDiffs": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回的差异样例条数" }
                },
                "required": ["leftPath", "rightPath"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        ToolSpec {
            name: "ottok_log_analyze".to_string(),
            description: "运维大日志流式诊断：按分钟聚合级别尖峰并聚类多行异常堆栈 Top-N 指纹。".to_string(),
            access_level: ToolAccessLevel::ReadOnly,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::Report,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "待分析日志文件路径" },
                    "topN": { "type": "integer", "minimum": 1, "maximum": 50, "description": "返回 Top-N 异常指纹数，默认 20" },
                    "maxBuckets": { "type": "integer", "minimum": 1, "maximum": 1440, "description": "最多返回的分钟桶数量，默认 120" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: default_read_budget,
        },
        // ================= 6 个写盘/变更核心工具（MCP 严禁暴露） =================
        ToolSpec {
            name: "ottok_clean".to_string(),
            description: "流式清洗文件（去 UTF-8 BOM、统一换行符、可选去空行）并输出新文件。".to_string(),
            access_level: ToolAccessLevel::CreateOutput,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::File,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "outputPath": { "type": "string" }
                },
                "required": ["path", "outputPath"],
                "additionalProperties": false
            }),
            default_budget: None,
        },
        ToolSpec {
            name: "ottok_transcode".to_string(),
            description: "流式字符集转码（GB18030/GBK/UTF-16 -> UTF-8）并输出新文件。".to_string(),
            access_level: ToolAccessLevel::CreateOutput,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::File,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "outputPath": { "type": "string" }
                },
                "required": ["path", "outputPath"],
                "additionalProperties": false
            }),
            default_budget: None,
        },
        ToolSpec {
            name: "ottok_mask".to_string(),
            description: "按列策略执行离线敏感字段脱敏并写出新文件。".to_string(),
            access_level: ToolAccessLevel::CreateOutput,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::File,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "outputPath": { "type": "string" }
                },
                "required": ["path", "outputPath"],
                "additionalProperties": false
            }),
            default_budget: None,
        },
        ToolSpec {
            name: "ottok_split".to_string(),
            description: "按行数或字节大小将大文件流式切分为多个分片文件。".to_string(),
            access_level: ToolAccessLevel::CreateOutput,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::FileSet,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "outputDir": { "type": "string" }
                },
                "required": ["path", "outputDir"],
                "additionalProperties": false
            }),
            default_budget: None,
        },
        ToolSpec {
            name: "ottok_chk_generate".to_string(),
            description: "为数据文件流式计算 SHA-256 并生成 file-sidecar-manifest-v1 .chk 清单文件。".to_string(),
            access_level: ToolAccessLevel::CreateOutput,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::ManifestSet,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "outputPath": { "type": "string" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            default_budget: None,
        },
        ToolSpec {
            name: "ottok_recipe_run".to_string(),
            description: "执行 ottok-recipe-v1 多步离线批处理流水线并输出目标产物。".to_string(),
            access_level: ToolAccessLevel::CreateOutput,
            input_artifact: ArtifactKind::File,
            output_artifact: ArtifactKind::FileSet,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "recipePath": { "type": "string" },
                    "inputPath": { "type": "string" },
                    "outputDir": { "type": "string" }
                },
                "required": ["recipePath", "inputPath", "outputDir"],
                "additionalProperties": false
            }),
            default_budget: None,
        },
        ToolSpec {
            name: "ottok_batch_rename".to_string(),
            description: "按规则原地批量重命名目录下文件并记录可撤销日志。".to_string(),
            access_level: ToolAccessLevel::Mutating,
            input_artifact: ArtifactKind::Directory,
            output_artifact: ArtifactKind::FileSet,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "dirPath": { "type": "string" }
                },
                "required": ["dirPath"],
                "additionalProperties": false
            }),
            default_budget: None,
        },
    ];

    for tool in &mut tools {
        if tool.access_level.is_mcp_analysis_allowed() {
            let schema = std::mem::take(&mut tool.input_schema);
            tool.input_schema = with_max_duration_ms(schema);
        }
    }
    tools
}

/// 仅返回允许经 MCP 通道暴露的分析工具（严格限定 `ReadOnly` 与 `ReadWithScratch`，共 10 个）。
pub fn mcp_analysis_tools() -> Vec<ToolSpec> {
    all_tools()
        .into_iter()
        .filter(|spec| spec.access_level.is_mcp_analysis_allowed())
        .collect()
}

/// 按名称查找任意核心注册工具。
pub fn find_tool(name: &str) -> Option<ToolSpec> {
    all_tools().into_iter().find(|spec| spec.name == name)
}

/// 按名称查找允许经 MCP 调用的分析工具（非分析类工具一律返回 `None`）。
pub fn find_mcp_tool(name: &str) -> Option<ToolSpec> {
    mcp_analysis_tools()
        .into_iter()
        .find(|spec| spec.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn mcp_analysis_tools_exposes_exact_ten_non_mutating_tools() {
        let tools = mcp_analysis_tools();
        assert_eq!(tools.len(), 10);

        let expected: HashSet<&str> = [
            "ottok_sniff",
            "ottok_inspect",
            "ottok_inspect_dir",
            "ottok_profile",
            "ottok_preview",
            "ottok_search",
            "ottok_chk_verify",
            "ottok_chk_verify_dir",
            "ottok_reconcile",
            "ottok_log_analyze",
        ]
        .into_iter()
        .collect();

        let actual: HashSet<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(actual, expected);

        for tool in &tools {
            assert!(
                matches!(
                    tool.access_level,
                    ToolAccessLevel::ReadOnly | ToolAccessLevel::ReadWithScratch
                ),
                "MCP tool {} must not be mutating: {:?}",
                tool.name,
                tool.access_level
            );
            assert_eq!(
                tool.input_schema
                    .get("additionalProperties")
                    .and_then(Value::as_bool),
                Some(false),
                "MCP tool {} must reject unknown properties",
                tool.name
            );
            let max_dur = tool
                .input_schema
                .get("properties")
                .and_then(|p| p.get("maxDurationMs"))
                .unwrap_or_else(|| panic!("MCP tool {} must declare maxDurationMs", tool.name));
            assert_eq!(max_dur.get("type").and_then(Value::as_str), Some("integer"));
            assert_eq!(max_dur.get("minimum").and_then(Value::as_u64), Some(100));
            assert_eq!(max_dur.get("maximum").and_then(Value::as_u64), Some(60_000));
        }

        let reconcile = find_mcp_tool("ottok_reconcile").unwrap();
        assert_eq!(reconcile.access_level, ToolAccessLevel::ReadWithScratch);
        assert!(
            reconcile
                .input_schema
                .get("properties")
                .and_then(|p| p.get("exportDiffPath"))
                .is_none()
        );

        let search = find_mcp_tool("ottok_search").unwrap();
        assert_eq!(search.access_level, ToolAccessLevel::ReadOnly);
        assert!(
            search
                .input_schema
                .get("properties")
                .and_then(|p| p.get("exportPath"))
                .is_none()
        );

        for forbidden in [
            "ottok_clean",
            "ottok_transcode",
            "ottok_mask",
            "ottok_split",
            "ottok_chk_generate",
            "ottok_recipe_run",
            "ottok_batch_rename",
        ] {
            assert!(
                find_mcp_tool(forbidden).is_none(),
                "mutating/create tool {forbidden} must not be exposed via MCP"
            );
            assert!(find_tool(forbidden).is_some());
        }
        assert_eq!(
            find_tool("ottok_recipe_run").unwrap().access_level,
            ToolAccessLevel::CreateOutput
        );
        assert_eq!(
            find_tool("ottok_batch_rename").unwrap().access_level,
            ToolAccessLevel::Mutating
        );
    }

    #[test]
    fn parses_data_access_level_and_clamps_read_budget() {
        assert_eq!(
            "metadata".parse::<DataAccessLevel>().unwrap(),
            DataAccessLevel::Metadata
        );
        assert_eq!(
            "MASKED".parse::<DataAccessLevel>().unwrap(),
            DataAccessLevel::Masked
        );
        assert_eq!(
            "Raw".parse::<DataAccessLevel>().unwrap(),
            DataAccessLevel::Raw
        );
        assert!("unknown".parse::<DataAccessLevel>().is_err());

        let max = ReadBudget::default();
        let req = ReadBudget {
            max_lines: 9999,
            max_bytes: 999_999,
            max_line_bytes: 999_999,
            max_duration_ms: 999_999,
        };
        assert_eq!(req.clamped(max), max);
    }
}
