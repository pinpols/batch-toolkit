use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

/// MCP Server 数据暴露等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum McpDataLevelArg {
    /// 仅返回统计与结构元数据，不返回样本行/明细/Top-K
    Metadata,
    /// 默认等级：对敏感字段、凭据与 PII 执行脱敏后返回
    Masked,
    /// 显式授权返回原始数据（仍强制擦除 Bearer/JWT/API Key 等凭据）
    Raw,
}

/// MCP 宿主客户端枚举（与 `batch_toolkit_core::McpHost` 保持一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum McpHostArg {
    /// Claude Code（~/.claude.json 或 <project>/.mcp.json）
    ClaudeCode,
    /// OpenAI Codex CLI（~/.codex/config.toml 或 <project>/.codex/config.toml）
    Codex,
    /// Antigravity（~/.gemini/config/mcp_config.json，仅全局用户级）
    Antigravity,
    /// 通用 MCP (JSON)（仅生成/复制标准 mcpServers JSON，不自动写盘）
    GenericJson,
}

/// MCP 配置作用域。
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum McpScopeArg {
    /// 当前用户全局配置
    User,
    /// 指定项目目录配置
    Project,
}

/// `ottok mcp` 配置管理与自检子命令。
#[derive(Subcommand)]
pub enum McpAction {
    /// 预览或一键写入 MCP 宿主配置（默认安全 dry-run，传入 --apply 后先备份 .bak 再原子合并）
    Setup {
        /// 目标 MCP 宿主客户端
        #[arg(long, value_enum)]
        host: McpHostArg,
        /// 允许读取的授权目录白名单（必填，可多次指定）
        #[arg(long = "allow-dir", required = true)]
        allow_dir: Vec<PathBuf>,
        /// 配置作用域（user / project，默认 user）
        #[arg(long, value_enum, default_value_t = McpScopeArg::User)]
        scope: McpScopeArg,
        /// 项目目录路径（当 --scope project 时必填）
        #[arg(long)]
        project_dir: Option<PathBuf>,
        /// 数据暴露等级（metadata / masked / raw，默认 masked）
        #[arg(long, alias = "data-tier", value_enum, default_value_t = McpDataLevelArg::Masked)]
        data_level: McpDataLevelArg,
        /// 自定义 MCP Server 名称（默认 ottok）
        #[arg(long)]
        server_name: Option<String>,
        /// 显式执行写入（未传入时仅 dry-run 预览）
        #[arg(long, default_value_t = false)]
        apply: bool,
        /// 以结构化 JSON 格式输出
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// 预览或移除指定宿主中的 OttoK MCP 配置条目（默认 dry-run，传入 --apply 执行）
    Uninstall {
        /// 目标 MCP 宿主客户端
        #[arg(long, value_enum)]
        host: McpHostArg,
        /// 配置作用域（user / project，默认 user）
        #[arg(long, value_enum, default_value_t = McpScopeArg::User)]
        scope: McpScopeArg,
        /// 项目目录路径（当 --scope project 时必填）
        #[arg(long)]
        project_dir: Option<PathBuf>,
        /// 自定义 MCP Server 名称（默认 ottok）
        #[arg(long)]
        server_name: Option<String>,
        /// 显式执行卸载（未传入时仅预览当前配置状态）
        #[arg(long, default_value_t = false)]
        apply: bool,
        /// 以结构化 JSON 格式输出
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// 查看全部 4 个受支持 MCP 宿主的当前配置状态
    Status {
        /// 可选项目目录路径（用于附带探测项目级配置）
        #[arg(long)]
        project_dir: Option<PathBuf>,
        /// 自定义 MCP Server 名称（默认 ottok）
        #[arg(long)]
        server_name: Option<String>,
        /// 以结构化 JSON 格式输出
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// 运行真实本地 stdio 握手自检（校验二进制、目录可读性及 10 工具 initialize/tools/list 握手）
    Doctor {
        /// 允许读取的授权目录白名单（可多次指定）
        #[arg(long = "allow-dir")]
        allow_dir: Vec<PathBuf>,
        /// 数据暴露等级（metadata / masked / raw，默认 masked）
        #[arg(long, alias = "data-tier", value_enum, default_value_t = McpDataLevelArg::Masked)]
        data_level: McpDataLevelArg,
        /// 可选项目目录路径（用于附带返回宿主状态）
        #[arg(long)]
        project_dir: Option<PathBuf>,
        /// 握手超时毫秒数（默认 5000）
        #[arg(long, default_value_t = 5_000)]
        timeout_ms: u64,
        /// 以结构化 JSON 格式输出
        #[arg(long, default_value_t = false)]
        json: bool,
    },
}

#[derive(Parser)]
#[command(
    name = "ottok",
    version,
    about = "OttoK — 纯离线批处理大文件预检、.chk 验签、检索、清洗分合、对账与造数工具"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Box<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// 毫秒级智能嗅探文件头部（分隔符、定长、BOM、换行符与配对 .chk）
    Sniff { file: PathBuf },
    /// 流式巡检大文件（字节数、行数、SHA-256、BOM、换行符、非法 UTF-8 与列数/定长异常）
    Inspect {
        file: PathBuf,
        #[arg(long)]
        delimiter: Option<char>,
        #[arg(long, default_value_t = false)]
        no_csv_quoted: bool,
        #[arg(long)]
        fixed_width: Option<usize>,
        #[arg(long, default_value_t = 0)]
        skip_header: u64,
        #[arg(long, default_value_t = 0)]
        skip_footer: usize,
        #[arg(long, default_value_t = 50)]
        max_issues: usize,
    },
    /// 轻量列 Schema 规则与精确十进制金额/笔数汇总核对
    ValidateRules {
        file: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long)]
        amount_col: Option<usize>,
        #[arg(long)]
        expected_count: Option<u64>,
        #[arg(long)]
        expected_sum: Option<String>,
        #[arg(long)]
        rules_json: Option<String>,
    },
    /// 生成对齐 batch-platform file-sidecar-manifest-v1 协议的 .chk 校验文件
    ChkGen {
        file: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        biz_date: Option<String>,
        #[arg(long)]
        batch_no: Option<String>,
        #[arg(long)]
        file_group: Option<String>,
        #[arg(long)]
        tenant_id: Option<String>,
        #[arg(long)]
        record_count: Option<u64>,
    },
    /// 核验单文件与其 .chk 伴随清单一致性
    ChkVerify {
        file: PathBuf,
        #[arg(long)]
        chk: Option<PathBuf>,
    },
    /// 目录级批量核验所有数据文件与伴随 .chk（模拟到达组 ALL_OF）
    ChkVerifyDir { dir: PathBuf },
    /// 流式预览大文件指定行范围或末尾 N 行（--tail）
    Preview {
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        start: u64,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long, default_value_t = false)]
        tail: bool,
    },
    /// 流式关键词/指定列检索大文件并可选导出命中行
    Search {
        file: PathBuf,
        #[arg(short, long)]
        query: String,
        #[arg(long, default_value_t = false)]
        case_sensitive: bool,
        #[arg(long)]
        column: Option<usize>,
        #[arg(long)]
        delimiter: Option<char>,
        #[arg(long, default_value_t = 100)]
        max_matches: usize,
        #[arg(long)]
        export: Option<String>,
    },
    /// 一键坏行剥离：将合法行与异常行分别流式写出
    Clean {
        file: PathBuf,
        #[arg(long)]
        clean_out: PathBuf,
        #[arg(long)]
        bad_out: PathBuf,
        #[arg(long)]
        delimiter: Option<char>,
        #[arg(long)]
        fixed_width: Option<usize>,
    },
    /// 流式去除 UTF-8 BOM 并统一换行符（lf / crlf）
    Normalize {
        file: PathBuf,
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value = "lf")]
        eol: String,
        #[arg(long, default_value_t = false)]
        keep_bom: bool,
    },
    /// 流式分片大文件（按行数或字节上限，可选保留表头并自动生成 .chk）
    Split {
        file: PathBuf,
        #[arg(long)]
        output_dir: String,
        #[arg(long)]
        max_lines: Option<u64>,
        #[arg(long)]
        max_bytes: Option<u64>,
        #[arg(long, default_value_t = false)]
        preserve_header: bool,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 按序流式合并多个文件
    Merge {
        #[arg(required = true)]
        files: Vec<String>,
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value_t = false)]
        skip_subsequent_headers: bool,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 双文件流式离线对账（按主键列或整行哈希）
    Reconcile {
        left: PathBuf,
        right: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long)]
        key_col: Option<usize>,
        #[arg(long, default_value_t = false)]
        no_skip_header: bool,
        #[arg(long)]
        export: Option<String>,
    },
    /// 按列规则对大文件执行离线脱敏（rules 格式如 "0:NAME,1:PHONE,2:BANK_CARD"）
    Mask {
        file: PathBuf,
        #[arg(short, long)]
        output: String,
        #[arg(long)]
        rules: String,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = false)]
        no_header: bool,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 流式生成仿真大文件（CSV / 定长），支持坏行注入与自动生成 .chk
    Mock {
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value_t = 1000)]
        rows: u64,
        #[arg(long, default_value = "csv")]
        format: String,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = 0)]
        bad_every: u64,
        #[arg(long, default_value_t = false)]
        no_chk: bool,
    },
    /// 流式字符集转码（GB18030 / GBK / UTF-16 / Windows-1252 → UTF-8）
    Transcode {
        file: PathBuf,
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value = "auto")]
        from: String,
        #[arg(long)]
        eol: Option<String>,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 探测文件字符集
    DetectEncoding { file: PathBuf },
    /// 零临时文件流式直检 .gz 压缩文件
    GzipInspect {
        file: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
    },
    /// 流式压缩或解压 .gz 文件
    Gzip {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = false)]
        decompress: bool,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 流式校验 JSONL / NDJSON 文件结构与顶层字段覆盖率
    JsonlInspect {
        file: PathBuf,
        #[arg(long, default_value_t = 50)]
        max_issues: usize,
    },
    /// 单趟流式列级数据画像（空值率、字节长、数值分布、Top-K）
    Profile {
        file: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = 5)]
        top_k: usize,
    },
    /// 目录级批量流式预检
    InspectDir { dir: PathBuf },
    /// 按 .ottok-schema.json 契约校验数据文件（含自动尾标提取）
    ValidateSchema {
        file: PathBuf,
        #[arg(long)]
        schema: PathBuf,
    },
    /// 按 .ottok-recipe.json 编排执行多步离线批处理流水线
    RunRecipe {
        file: PathBuf,
        #[arg(long)]
        recipe: PathBuf,
        #[arg(long)]
        output_dir: PathBuf,
    },
    /// 流式分隔符列数对齐修复（缺列补齐 / 多列截断或合并末列）
    Align {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long)]
        columns: usize,
        #[arg(long, default_value = "")]
        pad_value: String,
        #[arg(long, default_value = "MERGE_LAST")]
        overflow: String,
        #[arg(long, default_value_t = false)]
        no_header: bool,
    },
    /// 定长文件字节宽检测/对齐（支持 UTF-8 与 GBK 精确字节宽）
    FixedCheck {
        file: PathBuf,
        /// 字段定义 JSON 数组，例如 [{"name":"acct","width":12,"align":"LEFT","padChar":" "}]
        #[arg(long)]
        fields_json: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long, default_value = "UTF8")]
        encoding: String,
        #[arg(long, default_value_t = false)]
        truncate_overflow: bool,
    },
    /// 定长 ↔ 分隔符流式互转
    FixedConvert {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// FIXED_TO_DELIMITED 或 DELIMITED_TO_FIXED
        #[arg(long)]
        direction: String,
        #[arg(long)]
        fields_json: String,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value = "UTF8")]
        encoding: String,
        #[arg(long, default_value_t = false)]
        has_header: bool,
    },
    /// 按指定列值流式分组拆分
    SplitColumn {
        file: PathBuf,
        #[arg(short, long)]
        output_dir: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long)]
        column: usize,
        #[arg(long, default_value = "part_")]
        prefix: String,
        #[arg(long, default_value_t = false)]
        no_header: bool,
    },
    /// 运维大日志单遍流式诊断（分钟级 ERROR 尖峰 + 多行异常栈 TOP-N 聚合）
    LogAnalyze {
        file: PathBuf,
        #[arg(long, default_value_t = 20)]
        top_n: usize,
    },
    /// 运维大日志时间窗二分切片（毫秒定位起止偏移并流式导出）
    LogSlice {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        start: String,
        #[arg(long)]
        end: String,
        #[arg(long, default_value_t = false)]
        linear: bool,
    },
    /// 运维大日志按 traceId/关键词多行事件抽丝
    LogTrace {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// 关键词列表（逗号分隔）
        #[arg(long)]
        keywords: String,
        #[arg(long, default_value_t = false)]
        ignore_case: bool,
        #[arg(long, default_value_t = 0)]
        max_events: u64,
    },
    /// 目录批量文件重命名（默认 Dry-Run 预览，传入 --apply 执行）
    Rename {
        dir: PathBuf,
        #[arg(long, default_value = "")]
        find: String,
        #[arg(long, default_value = "")]
        replace: String,
        #[arg(long, default_value_t = false)]
        regex: bool,
        #[arg(long, default_value = "")]
        template: String,
        #[arg(long, default_value = "")]
        prefix: String,
        #[arg(long, default_value = "")]
        suffix: String,
        #[arg(long, default_value_t = false)]
        apply: bool,
    },
    /// JSONL / JSON 数组 → CSV 流式转换（支持嵌套字段点号扁平化）
    JsonToCsv {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = false)]
        no_flatten: bool,
        #[arg(long, default_value_t = false)]
        no_header: bool,
    },
    /// CSV / 分隔符 → JSONL 或 JSON 数组流式转换
    CsvToJson {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = false)]
        array: bool,
        #[arg(long, default_value_t = false)]
        no_header: bool,
        #[arg(long, default_value_t = false)]
        strings_only: bool,
    },
    /// 无换行纯定长 .bin/.dat ↔ 分隔符流式互转（支持 GBK / UTF-8 字节宽）
    BinConvert {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// BIN_TO_DELIMITED 或 DELIMITED_TO_BIN
        #[arg(long)]
        direction: String,
        #[arg(long)]
        fields_json: String,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value = "GBK")]
        encoding: String,
        #[arg(long, default_value_t = false)]
        has_header: bool,
    },
    /// 十六进制 Hex 预览与文件魔数识别
    HexPreview {
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        offset: u64,
        #[arg(long, default_value_t = 256)]
        bytes: usize,
    },
    /// 启动纯本地 stdio MCP Server，或执行 setup/uninstall/status/doctor 配置与自检子命令
    Mcp {
        /// 可选配置管理与自检子命令（缺省时启动纯本地 stdio MCP Server）
        #[command(subcommand)]
        action: Option<McpAction>,
        /// 允许读取的授权目录白名单（可多次指定，仅启动 stdio Server 时生效）
        #[arg(long = "allow-dir")]
        allow_dir: Vec<PathBuf>,
        /// 显式放弃目录围栏限制（危险选项；未提供 --allow-dir 时必须显式开启，仅启动 stdio Server 时生效）
        #[arg(long, default_value_t = false)]
        unrestricted_paths: bool,
        /// 数据暴露等级（metadata / masked / raw，默认 masked，仅启动 stdio Server 时生效）
        #[arg(long, alias = "data-tier", value_enum)]
        data_level: Option<McpDataLevelArg>,
        /// 单次工具响应体字节上限（默认 65536 = 64 KiB，仅启动 stdio Server 时生效）
        #[arg(long)]
        max_response_bytes: Option<usize>,
        /// 单次会话累计响应字节配额（默认 4194304 = 4 MiB，仅启动 stdio Server 时生效）
        #[arg(long)]
        max_session_bytes: Option<u64>,
        /// 最大并发工具执行线程数（默认 4，仅启动 stdio Server 时生效）
        #[arg(long)]
        max_concurrent: Option<usize>,
        /// 单条 JSON-RPC stdin 输入帧最大字节数（默认 1048576 = 1 MiB，仅启动 stdio Server 时生效）
        #[arg(long)]
        max_input_bytes: Option<usize>,
    },
}
