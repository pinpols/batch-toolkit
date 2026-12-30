# OttoK AI 接入规范：纯本地 stdio `ottok mcp`

> **状态**：**A0–A2 已实现并验收通过**（基线 `main@3b80971`），纯本地 stdio `ottok mcp` 为 OttoK 唯一官方 AI 集成架构。  
> **关联规范**：[AGENTS.md](../AGENTS.md) · [产品需求规格](PRD.md) · [Rust 编码规范](RUST_STANDARDS.md) · [工程规范](ENGINEERING.md)

---

## 1. 架构决策与离线边界

OttoK 是**离线优先、零后端强依赖**的批处理大文件前哨工具箱。Rust Core 负责恒定内存的流式计算、校验、路径围栏与数据脱敏；AI 推理与多轮编排统一交由用户已安装的外部 AI 宿主（Claude Code、OpenAI Codex CLI、Antigravity，以及 Cherry Studio / Cline / Claude Desktop 等任意标准 stdio MCP 客户端）通过纯本地 stdio **MCP（Model Context Protocol）** 调用 `ottok mcp` 完成。`ottok mcp` 与底层大模型完全解耦，在 Claude Code、Cherry Studio、Cline 等支持本地 MCP 的客户端中接入 DeepSeek 或其他任意模型即可直接调用全部 10 个分析工具。

> **架构决策备忘（明确不做桌面内置 LLM）**：  
> 经评审决定，OttoK 桌面端**不构建**内置大模型客户端、不引入 LLM 外联开关、不管理模型 API Key，也不规划桌面内置 AI 面板或 Agent 调度器。外部 AI IDE / Agent 宿主已完整覆盖模型选择、上下文管理与多轮推理；放弃桌面内置 LLM 可确保 `OttoK` 桌面端保持纯粹的离线优先边界（零大模型网络通道、零模型凭据面、零额外安全攻击面）。

### 1.1 离线优先与外联边界

| 层次 / 组件                 | 默认网络行为 | 精确边界与安全约束                                                                                                                     |
| --------------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/core` & `ottok` CLI | 零网络依赖   | 严禁引入任何网络请求或数据库连接依赖（含纯本地 stdio 的 `ottok mcp`），物理断网环境 100% 可用                                          |
| 桌面端默认态 (`src-tauri`)  | 零自动外联   | 启动、打开文件与常规处理 0 自动网络请求；仅允许用户手动点击触发的应用更新检查（`cmd_check_app_update`）                                |
| `platformEnabled`           | `false`      | 桌面端唯一可选业务外联开关：仅在用户主动开启「连接 OtterFlow 平台」后，经 `platform_client` 直连 `batch-platform`（Cookie 仅驻内存）   |
| `ottok mcp`（本地 stdio）   | 零网络外联   | 由外部宿主显式拉起并按行经 `stdin`/`stdout` 通信；因宿主可能将返回 JSON 发送给外部模型，强制启用路径围栏、默认 `Masked` 脱敏与字节配额 |

---

## 2. A0 核心基础层实现（`crates/core`，零网络下沉）

所有路径安全、工具元数据、三级数据脱敏、流式读取预算与有界目录扫描均收敛在 `crates/core`，由单元测试与集成测试完整覆盖。

### 2.1 路径围栏与防存在性探测（`crates/core/src/path_guard.rs`）

- **打开前拦截特殊文件**：`reject_special_input_path(path: &Path) -> Result<(), InspectError>` 先调用 `symlink_metadata` + `metadata`，在打开任何文件句柄前拒绝目录（针对文件入口）、Unix FIFO（命名管道）、块/字符设备（如 `/dev/null`、`/dev/zero`）与 Socket，杜绝阻塞死锁与无限流耗尽。
- **无存在性 Oracle 的 `PathJail`**：
  - `PathJail::new(allowed_dirs: Vec<PathBuf>, unrestricted: bool) -> Result<Self, InspectError>` 在 `!unrestricted && allowed_dirs.is_empty()` 时默认拒绝启动（fail-closed），并对所有授权目录做规范化；
  - 严格使用**组件级 `Path::starts_with`** 比对规范化路径（禁止裸字符串前缀匹配，确保 `/data/in` 拒绝 `/data/in_secret`），解析符号链接并阻断逃逸出授权目录的链接目标；
  - **消除文件系统存在性/类型 Oracle**：在 `!unrestricted` 模式下，先通过规范化最深已存在祖先路径完成逻辑围栏校验，**再**执行 `reject_special_input_path` 与真实文件检查；因此任何位于 `--allow-dir` 之外的路径（无论是否存在、是否为目录或 `/dev/null`）一律返回统一的通用 `PATH_DENIED` 错误，绝不泄露宿主机目录与文件存在性；
  - `validate_file` / `validate_dir` 同时守护所有单文件入参、`ottok_chk_verify` 的显式或隐式配对 `.chk` 路径以及目录扫描的每一个成员文件。

### 2.2 三级数据访问控制与脱敏引擎（`crates/core/src/ai_context.rs`）

定义统一的 `DataAccessLevel`（`#[serde(rename_all = "SCREAMING_SNAKE_CASE")]`，与 `ToolAccessLevel`、`ArtifactKind` 保持一致，线格式如 `"dataLevel": "MASKED"`；CLI 参数 `--data-level` / 别名 `--data-tier` 大小写不敏感地接受 `metadata | masked | raw`）：

| `DataAccessLevel` | 默认性   | 允许输出的内容                                                                                                      | 强制安全约束                                                                                                            |
| ----------------- | -------- | ------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `Metadata`        | 可选最严 | 文件字节数、总行数、编码/BOM、换行风格、列数、空值率、字节长度范围、错误类型计数、SHA-256 与受保护统计指标          | 彻底剥离全部样本行、异常详情片段、`topValues`、对账差异值、日志堆栈样本与数据行伪表头；抑制疑似标识符列与小样本统计     |
| `Masked`          | **默认** | `Metadata` + 经统一脱敏器处理后的样本行、异常片段、`topValues`（上限 10 项并计入 `BudgetMeta`）、差异明细与日志堆栈 | 脱敏全部 PII（含国际/分隔符手机号、18 位身份证、分组/连续银行卡、邮箱、IPv4、表头敏感列）+ 全部凭据/令牌 + 绝对路径基名 |
| `Raw`             | 显式开启 | 允许输出业务数据原文（需启动时显式传入 `--data-level raw`），仍受路径围栏、单次响应上限与会话字节配额约束           | **即使在 `Raw` 模式下仍强制永远脱敏全部凭据与令牌**（15+ 类模式），绝不放行任何密钥或认证凭据                           |

**已落地的共享脱敏与路径剥离能力（`crates/core/src/ai_context.rs`）**：

1. **15+ 类永不放行的凭据/令牌脱敏（全级别强制执行，含 `Raw`）**：
   - PEM 私钥整块及单行头（`-----BEGIN ... PRIVATE KEY-----`）；
   - `Authorization: Bearer <token>`、`Authorization: Basic <base64>` 及独立 `Basic <base64>` 凭据；
   - HTTP `Cookie:` / `Set-Cookie:` 整行值；
   - URL 内嵌凭据（`scheme://user:pass@host`）；
   - JWT（三段式 `eyJ...`）；
   - 主流 API / 云 / 平台令牌：`sk-*`、`sk_*`、`rk_*`、`pk_live_*`、`ak-*`、`AKIA*`、`ghp_*`、`gho_*`、`github_pat_*`、`xox[baprs]-*`、`AIza*`、`ya29.*`；
   - KV / JSON / YAML / TOML / 环境变量 / URL 查询参数密钥（匹配 `password`、`passwd`、`pwd`、`secret`、`api_key`/`apikey`、`access_key`、`private_key`、`token`、`sessionid`/`jsessionid`/`phpsessid`、`credential`、`passphrase`、`session`、`sid`，覆盖 `DB_PASSWORD=`、`JWT_SECRET=`、`AWS_SECRET_ACCESS_KEY=`、`secret_key=`、`?token=` 与 JSON 引号键值，同时排除 `max_tokens`、`prompt_tokens`、`total_tokens` 等无害计数字段）；
   - 在 `crates/core/src/log_ops/mod.rs` 的 `build_error_fingerprint` 中先执行 `redact_secrets` 再将数字归并为 `#`，防止日志指纹半截泄漏凭据。
2. **`Masked` 模式 PII 与表头感知列脱敏（复用 `mask::apply_mask`）**：
   - 识别中国大陆手机号（含 `+86` 及 `-`/空格分隔格式）、18 位身份证号（含 `ID` 前缀紧邻）、16–19 位银行卡号（连续或 4 位分组）、邮箱与 IPv4；
   - 对分隔符文件提供表头感知列掩码（`sanitize_preview_with_header`、`sanitize_profile_report_with_header`、`sanitize_search_report_with_header`、`sanitize_reconcile_report_with_header`），覆盖 `startLine > 1`、`tail` 模式、`hasHeader: false` 启发式表头探测以及 RFC 4180 多行引号续行场景；
   - `ottok_profile` 针对疑似数字标识符列（含 `hasHeader: false` 场景）与聚合样本量 `< 5` 的列自动抑制 `numericMin`/`numericMax`/`numericSum`，并在 `Metadata`/`Masked` 中清理表头 PII 与 `ChkManifest` 可选元数据字段（`tenantId`、`batchNo`、`fileGroupCode`、`bizDate`、`generatedAt`）。
3. **跨平台绝对路径剥离（含空格与 CJK 字符）**：
   - 提供 `sanitize_file_label`、`strip_absolute_paths_in_text` 与 `strip_known_paths_in_text`，将 POSIX 与 Windows（含 `\\?\`、空格目录、中文/CJK 目录名）绝对路径统一剥离为文件名，覆盖全部工具响应字段与错误信息。
4. **不可信内容隔离与载荷摘要**：提供 `wrap_untrusted_context` 与 `compute_payload_digest`（SHA-256 十六进制）。

### 2.3 四级工具访问控制与强类型 Artifact 注册表（`crates/core/src/tool_registry.rs`）

权威注册表在 `crates/core/src/tool_registry.rs` 定义了全部 17 个核心工具规格 `ToolSpec`（`name`、`description`、`access_level`、`input_artifact`、`output_artifact`、`input_schema`、`default_budget`），其中所有枚举均标注 `#[serde(rename_all = "SCREAMING_SNAKE_CASE")]`：

#### 四级 `ToolAccessLevel`

| `ToolAccessLevel` | 精确语义                                                                         | MCP 暴露 | 权威工具清单（`all_tools()` 共 17 个）                                                                                                                                                        |
| ----------------- | -------------------------------------------------------------------------------- | -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ReadOnly`        | 仅流式读取授权输入，不创建任何临时文件或输出文件                                 | 是（9）  | `ottok_sniff`、`ottok_inspect`、`ottok_inspect_dir`、`ottok_profile`、`ottok_preview`、`ottok_search`（**禁 `exportPath`**）、`ottok_chk_verify`、`ottok_chk_verify_dir`、`ottok_log_analyze` |
| `ReadWithScratch` | 不修改输入、不产生用户可见输出文件，仅在超大文件外排对账时使用临时分桶并自动清理 | 是（1）  | `ottok_reconcile`（**显式禁止 `exportDiffPath` 及任何写盘导出参数**；取消/结束由 RAII 自动清理临时目录）                                                                                      |
| `CreateOutput`    | 新建衍生业务产物，不覆盖原输入文件                                               | **否**   | `ottok_clean`、`ottok_transcode`、`ottok_mask`、`ottok_split`、`ottok_chk_generate`、`ottok_recipe_run`                                                                                       |
| `Mutating`        | 原地修改或重命名已有文件                                                         | **否**   | `ottok_batch_rename`                                                                                                                                                                          |

`tool_registry::mcp_analysis_tools()` **严格仅返回 `ReadOnly` + `ReadWithScratch`（精确 10 个分析工具）**；每个工具的 `input_schema` 均声明 `"additionalProperties": false`，从协议层和运行时双重阻断未知参数及任何 `exportPath` / `exportDiffPath` 写盘参数。

#### 强类型 `ArtifactKind`

所有工具显式声明输入与输出产物类别：`None` | `File` | `Directory` | `FileSet` | `ManifestSet` | `Report`（序列化为 `SCREAMING_SNAKE_CASE`），精确区分单文件（`File`）、双文件/分片集合（`FileSet`）、目录（`Directory`）、伴随清单集合（`ManifestSet`）与观测报告（`Report`）。

### 2.4 读时流式预算、超时看门狗与帧上限

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadBudget {
    pub max_lines: usize,       // 默认 100
    pub max_bytes: usize,       // 默认 65_536 (64 KiB)
    pub max_line_bytes: usize,  // 默认 4_096 (4 KiB；超长行读至上限后流式跳过剩余字节至 \n，不进堆)
    pub max_duration_ms: u64,   // 默认 30_000 ms
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetMeta {
    pub truncated: bool,
    pub returned_bytes: usize,
    pub returned_lines: usize,
    pub omitted_items: usize,
    pub data_level: DataAccessLevel,
}
```

- **读时流式预览（`crates/core/src/sample.rs`）**：`preview_lines_budgeted` / `preview_tail_budgeted` 返回 `BudgetedPreview`，在读取循环内实时强制执行 `max_line_bytes`、`max_bytes`、`max_lines`、`max_duration_ms`，自动探测并解码 `GB18030 / GBK / UTF-16` 后按 UTF-8 字符边界安全截断；20 MiB 超长单行实测峰值 RSS 保持在 ~11 MiB。
- **有界目录扫描（`batch_inspect.rs` / `sidecar.rs`）**：
  - `inspect_directory_bounded`（`DirectoryInspectOptions`）与 `verify_directory_chk_bounded`（`DirectoryChkOptions`）在目录枚举与扫描期间即强制执行 `max_files`（默认 200，MCP 硬上限 500）、`max_total_bytes`（默认/硬上限 2 GiB）与 `max_duration_ms`（使用 `Instant::checked_add` 消除 Windows QPC 溢出 panic）；
  - 目录内的符号链接子目录会被安全跳过而不中断整目录扫描；当目录验签因预算截断时，强制 `allVerified = false` 杜绝假阳性通过。
- **全工具硬超时与防内存放大**：
  - `ottok mcp` 维护单线程共享 `DeadlineWatchdog`（基于 `checked_add`），为全部 10 个工具统一强制执行 `maxDurationMs`（钳制至 `100 ms ..= 60_000 ms`，默认 `30_000 ms`），超时立即触发 `CancelToken`；
  - `ottok_inspect` 强制钳制 `skipFooterLines <= 256`，防止宽行大文件的 `footer_window` 内存放大。
- **线缆帧与会话配额上限**：
  - `stdin` 输入帧：`--max-input-bytes`（默认 `1_048_576` = 1 MiB，最小 `64` B），读流阶段超限即拒绝并返回 `-32600` 防止 OOM；
  - 最终 JSON-RPC 线缆响应：`--max-response-bytes`（默认 `65_536` = 64 KiB，最小 `256` B），在**最终序列化后的线缆帧字节级**执行截断并保留 `tool`/`dataLevel`/`budget` 元数据；
  - 会话累计字节配额：`--max-session-bytes`（默认 `4_194_304` = 4 MiB，最小 `256` B），调用前先预检余量，发送前通过原子 CAS 扣减实际线缆字节，防止并发竞态绕过配额。

---

## 3. A1 + A2 `ottok mcp` 本地 MCP Server 规范

### 3.1 启动参数与双维度授权分离

```bash
# 推荐安全默认：路径围栏 + Masked 脱敏 + 64 KiB 单次响应 / 4 MiB 会话配额
ottok mcp --allow-dir /data/incoming

# 授权多个目录 + 最严 Metadata 级别（不返回任何行样本与 Top-K 值）
ottok mcp --allow-dir /data/incoming --allow-dir /data/logs --data-level metadata

# 显式开启业务原文（仍强制脱敏全部 15+ 类凭据/令牌，且仍受路径围栏与字节配额约束）
ottok mcp --allow-dir /data/incoming --data-level raw

# 显式放开路径围栏（仅限受信本机开发场景，仍默认 Masked 脱敏）
ottok mcp --unrestricted-paths --data-level masked
```

| 参数                   | 默认值       | 校验与说明                                                                                          |
| ---------------------- | ------------ | --------------------------------------------------------------------------------------------------- |
| `--allow-dir <DIR>`    | 无（可重复） | 允许访问的目录白名单；与 `--unrestricted-paths` 均未提供时**拒绝启动（退出码 2，stdout 为空）**     |
| `--unrestricted-paths` | `false`      | 显式放开路径围栏（独立于 `--data-level`，不会放宽脱敏等级，特殊文件仍被拒开）                       |
| `--data-level`         | `masked`     | 数据访问等级：`metadata` \| `masked` \| `raw`（兼容别名 `--data-tier`；工具调用不可越级提升）       |
| `--max-response-bytes` | `65536`      | 单次 `tools/call` 最终 JSON-RPC 线缆响应最大字节数（最小 `256` B，默认 64 KiB）                     |
| `--max-session-bytes`  | `4194304`    | 单次 MCP 会话累计返回最大线缆字节数（最小 `256` B，默认 4 MiB），超额返回 `SESSION_BUDGET_EXCEEDED` |
| `--max-concurrent`     | `4`          | 有界执行工作池最大并发任务数（必须 `> 0`）                                                          |
| `--max-input-bytes`    | `1048576`    | `stdin` 单条 JSON-RPC 输入帧硬上限（最小 `64` B，默认 1 MiB），超限拒绝并返回 `-32600`              |

### 3.2 传输层、协议合规与非阻塞并发取消（`crates/cli/src/mcp/mod.rs`）

- **纯标准库零网络实现**：`crates/cli/src/mcp/` 仅依赖 `std`、`serde`、`serde_json`、`clap` 与 `batch_toolkit_core`；行分隔 JSON-RPC 2.0 走 `stdin`/`stdout`，诊断日志仅写 `stderr`。
- **协议协商与严格状态机**：
  - 协议版本 `2024-11-05`（宿主声明更高版本如 `2025-03-26` 时平稳协商至 `2024-11-05`）；
  - 未完成 `initialize` → `notifications/initialized` 前调用 `tools/list` / `tools/call` 返回 `-32002`；
  - 合法请求 `id` 支持有符号/无符号整数与字符串，显式 `{"id": null}` 或浮点 `id` 返回 `-32600`，无 `id` 的通知绝不返回响应；非法 JSON 返回 `-32700`，未知方法返回 `-32601`；
  - 支持非阻塞并发 `ping`。
- **并发池、毫秒级取消与退出清理**：
  - 独立 `stdin` 读取线程 + 有界工作线程池（`max_concurrent`）+ `Mutex` 串行 `stdout` 写出器 + `ActiveRequests`（`RequestId -> CancelToken`，RAII 自动注销）+ `DeadlineWatchdog`；
  - 收到 `notifications/cancelled`（支持字符串或数字 `requestId`）立即置位 `CancelToken` 并返回 `-32800`；长任务支持节流进度通知 `notifications/progress`（间隔 `>= 250 ms`）；
  - 读到 `stdin` EOF 时广播取消全部在途任务、回收全部工作线程与临时分桶目录后以退出码 `0` 干净退出；
  - 业务/路径/参数/配额错误以 `tools/call` `isError: true` 返回（且错误文本已剥离路径与凭据），绝不崩溃主循环。

### 3.3 10 个 MCP 分析工具清单与对齐业务 DTO

所有返回结果均包装在统一 `camelCase` 封套 `{ tool, dataLevel, redactionCount, budget, truncationReason?, skippedFiles?, data }` 中，`data` 与 [`src/types/toolkit.ts`](../src/types/toolkit.ts) 及 [`src/types/ops.ts`](../src/types/ops.ts) 的权威 DTO 对齐：

| 批次 | Tool 名称              | `ToolAccessLevel` | `ArtifactKind`         | 对齐 DTO 类型                           | 关键安全锁与预算约束                                                                                     |
| ---- | ---------------------- | ----------------- | ---------------------- | --------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| A1   | `ottok_sniff`          | `ReadOnly`        | `File` → `Report`      | `FileSniffResult`                       | 仅读前 64 KiB；配对 `.chk` / 数据文件越界时隐匿存在性                                                    |
| A1   | `ottok_inspect`        | `ReadOnly`        | `File` → `Report`      | `FileInspectReport`                     | `skipFooterLines <= 256`、`maxIssues <= 200`；`Metadata` 剥离 `issues[].detail`                          |
| A1   | `ottok_inspect_dir`    | `ReadOnly`        | `Directory` → `Report` | `DirectoryInspectReport`                | 走 `inspect_directory_bounded`（`maxFiles <= 500`、`maxTotalBytes <= 2 GiB`），跳过软链子目录            |
| A1   | `ottok_profile`        | `ReadOnly`        | `File` → `Report`      | `FileProfileReport`                     | 防 `hasHeader: false` 与无表头绕过；抑制敏感数字列及 `< 5` 样本统计；`Masked` `topValues <= 10` 计入截断 |
| A1   | `ottok_chk_verify`     | `ReadOnly`        | `File` → `Report`      | `ChkVerifyResult`                       | 同时校验数据文件与显式/配对 `.chk` 落于 `PathJail`（兼容围栏内软链）；脱敏 `ChkManifest` 可选字段        |
| A1   | `ottok_chk_verify_dir` | `ReadOnly`        | `Directory` → `Report` | `DirectoryChkVerifyReport`              | 走 `verify_directory_chk_bounded`，截断时强制 `allVerified = false`，剥离异常明细中的宿主路径            |
| A2   | `ottok_preview`        | `ReadOnly`        | `File` → `Report`      | `BudgetedPreview`（扩展 `FilePreview`） | 走读时预算预览；`startLine > 1`/`tail`/`hasHeader: false`/多行引号续行均受表头敏感列脱敏保护             |
| A2   | `ottok_search`         | `ReadOnly`        | `File` → `Report`      | `FileSearchReport`                      | **强制锁死 `exportPath = None`**；命中片段按预算截断并执行表头感知脱敏                                   |
| A2   | `ottok_reconcile`      | `ReadWithScratch` | `FileSet` → `Report`   | `ReconcileReport`                       | **显式禁止 `exportDiffPath`**；双文件（`leftPath` + `rightPath`），取消/结束自动清临时分桶目录           |
| A2   | `ottok_log_analyze`    | `ReadOnly`        | `File` → `Report`      | `LogAnalyzeReport`                      | 指纹归并前即擦除凭据；限制分钟桶与 Top-N 异常簇，`Metadata` 剥离堆栈样本                                 |

> **其他权威 DTO 说明**：`OttokSchemaContract`（`.ottok-schema.json`）与 `OttokRecipe`（`.ottok-recipe.json`）仍作为离线 CLI 与桌面端契约标准保留在 [`src/types/toolkit.ts`](../src/types/toolkit.ts)；其中写盘/变更类命令（如 `ottok_recipe_run`、`ottok_batch_rename`）仅由用户直接通过离线 CLI 或桌面端执行，不经 MCP 暴露。

### 3.4 一键配置、自检与宿主接入指南

除手动编辑宿主配置文件外，OttoK 提供零网络依赖的 CLI 一键配置/自检命令（底层共享引擎位于 `crates/core/src/mcp_setup.rs`）以及桌面端纯离线向导，支持 **Claude Code**（`claude-code`）、**OpenAI Codex CLI**（`codex`）、**Antigravity**（`antigravity`）与 **通用 MCP (JSON)**（`generic-json`，仅生成/复制标准 `mcpServers` JSON，不自动写盘，适用于 Cherry Studio / Cline / Claude Desktop 等可接 DeepSeek 或任意模型的标准 stdio MCP 客户端）。

#### 1) CLI 一键配置与自检（`ottok mcp setup / uninstall / status / doctor`）

```bash
# 1. 默认 dry-run 预览配置片段与目标文件路径（自动填入当前 ottok 绝对路径，不修改磁盘）
ottok mcp setup --host claude-code --allow-dir /path/to/batch-files

# 2. 显式 --apply 写入配置（先在同目录生成带时间戳的 .bak 备份，再原子合并写入）
ottok mcp setup --host claude-code --allow-dir /path/to/batch-files --data-level masked --apply
ottok mcp setup --host codex --allow-dir /path/to/batch-files --scope project --project-dir /path/to/repo --apply
ottok mcp setup --host antigravity --allow-dir /path/to/batch-files --apply

# 3. 为 Cherry Studio / Cline / Claude Desktop 等任意标准 MCP 客户端生成通用 JSON（仅预览/复制，不支持 --apply）
ottok mcp setup --host generic-json --allow-dir /path/to/batch-files

# 4. 查看 4 个宿主的接入状态（支持 --project-dir 与 --json）
ottok mcp status --json

# 5. 运行端到端本地自检（检查二进制与目录可读性，并真实拉起 stdio 校验 2024-11-05 握手与 10/10 工具）
ottok mcp doctor --allow-dir /path/to/batch-files --data-level masked --json

# 6. 安全卸载指定宿主的 ottok 条目（默认预览，加 --apply 执行；仅删 ottok，保留兄弟配置与注释）
ottok mcp uninstall --host claude-code --scope user --apply
```

- **完整参数说明**（与 `ottok mcp <subcmd> --help` 1:1 对齐；父级 `ottok mcp` 选项仅用于无子命令启动 stdio Server，与子命令混用时必须写在子命令之后）：
  - `ottok mcp setup --host <claude-code|codex|antigravity|generic-json> --allow-dir <DIR>... [--scope user|project] [--project-dir <DIR>] [--data-level masked|metadata|raw] [--server-name <NAME>] [--apply] [--json]`（`--server-name` 默认 `ottok`，严格校验 `^[A-Za-z0-9_-]{1,64}$`；`--data-level` 兼容 `--data-tier` 别名）
  - `ottok mcp uninstall --host <claude-code|codex|antigravity|generic-json> [--scope user|project] [--project-dir <DIR>] [--server-name <NAME>] [--apply] [--json]`
  - `ottok mcp status [--project-dir <DIR>] [--server-name <NAME>] [--json]`
  - `ottok mcp doctor [--allow-dir <DIR>...] [--data-level masked|metadata|raw] [--project-dir <DIR>] [--timeout-ms <MS>] [--json]`（`--timeout-ms` 默认 `5000`；`--project-dir` 用于附带探测项目级宿主状态；`--data-level` 兼容 `--data-tier` 别名）
- **安全与无损合并红线**：
  - **最小权限强制**：`--allow-dir` 必须非空，拒绝生成 `--unrestricted-paths`；逐个校验目录存在且为真实目录（拒绝 FIFO/特殊文件）；选择 `--data-level raw` 时显式输出中文安全提示；
  - **备份与原子替换**：`--apply` 写入既有文件前自动创建同目录带时间戳 `.bak` 备份，再通过同目录临时文件原子替换；
  - **Fail-Closed 保守合并**：支持自动写入的 JSON 宿主（Claude Code / Antigravity）完整保留 `mcpServers.<name>` 之外的全部字段，遇非法标准 JSON 或 `mcpServers` 非对象直接拒绝覆盖；Codex（TOML）精准更新 `[mcp_servers.<name>]` 并保留其他表与注释，遇 `[mcp_servers]` 下内联表（`ottok = { ... }`）拒绝覆盖并提示手动处理；
  - **作用域与自动写盘约束**：Antigravity 仅支持 `--scope user`（全局配置 `~/.gemini/config/mcp_config.json`），传入 `--scope project` 时返回明确错误；`generic-json` 仅支持 `--scope user` 生成与复制标准 `mcpServers` JSON 片段（`supportsAutoApply = false`），对其调用 `--apply` 或 `uninstall` 时返回清晰引导，不自动写盘；
  - **卸载幂等**：目标宿主未配置 `ottok` 时幂等返回 `removed: false`，不破坏其他配置。

#### 2) OttoK 桌面端「设置 → AI 接入 (MCP)」纯离线向导

在 OttoK 桌面端打开「设置」弹窗并切换至 **`AI 接入 (MCP)`** 标签页，可无需手写配置直接完成接入（**纯本地 stdio · 零联网 · 仅只读分析**，桌面端不内置 LLM 或模型 API Key）：

- **一键补齐 CLI**：若本机尚未安装 `ottok` 命令行，向导顶部提供行内一键安装按钮；
- **可视化选择授权目录与数据等级**：通过系统目录选择器添加/移除 `--allow-dir` 列表（持久化于本机 `localStorage`，执行「清理本地数据」时同步清空），并在 `脱敏 (推荐)`（默认 `MASKED`）、`仅元数据`（`METADATA`）与 `原文 (仍去凭据)`（`RAW`，附醒目安全警告）间切换；
- **宿主与作用域切换**：支持 `Claude Code` / `Codex` / `Antigravity` / `通用 MCP (JSON)`（已配置宿主带绿色状态徽标）与 `全局用户` / `项目目录` 切换（Antigravity 与 `通用 MCP (JSON)` 自动锁定 `全局用户`）；
- **实时预览、安全写入与自检**：实时展示目标配置文件路径、JSON/TOML 配置片段与官方 CLI 命令，支持「复制配置」、「一键写入配置」（成功后回显 `.bak` 备份路径；选中 `通用 MCP (JSON)` 时自动隐藏/禁用自动写盘与移除按钮，引导直接复制粘贴）、「移除配置」，以及「运行自检 (Doctor)」展示逐项检查状态与 `10/10` 工具握手结果。

#### 3) 手动宿主配置示例（按宿主格式分别提供）

不同 AI 宿主采用不同的配置文件格式，切勿混用单一 JSON。`ottok mcp` 与模型解耦，在 Claude Code、Cherry Studio、Cline 等支持本地 stdio MCP 的客户端中配置 DeepSeek 或其他模型即可直接调用全部 10 个分析工具：

##### Claude Code（JSON `mcpServers` 或 CLI 注册）

用户级配置 `~/.claude.json` 或项目级配置 `<project>/.mcp.json`：

```json
{
  "mcpServers": {
    "ottok": {
      "command": "ottok",
      "args": ["mcp", "--allow-dir", "/path/to/batch-files", "--data-level", "masked"]
    }
  }
}
```

或使用官方命令行注册：

```bash
claude mcp add ottok -- ottok mcp --allow-dir /path/to/batch-files --data-level masked
```

##### OpenAI Codex CLI（TOML + `codex mcp add`）

Codex 使用 **TOML** 配置文件（用户级 `~/.codex/config.toml` 或项目级 `<project>/.codex/config.toml`，非 JSON）：

```toml
[mcp_servers.ottok]
command = "ottok"
args = ["mcp", "--allow-dir", "/path/to/batch-files", "--data-level", "masked"]
```

或使用官方命令行注册：

```bash
codex mcp add ottok -- ottok mcp --allow-dir /path/to/batch-files --data-level masked
```

##### Antigravity（JSON `mcpServers`，仅全局用户级）

全局用户配置文件 `~/.gemini/config/mcp_config.json`（仅支持 `user` 作用域，不支持项目级）：

```json
{
  "mcpServers": {
    "ottok": {
      "command": "ottok",
      "args": ["mcp", "--allow-dir", "/path/to/batch-files", "--data-level", "masked"]
    }
  }
}
```

##### 通用 MCP (JSON)（`generic-json`，仅生成与复制）

适用于 **Cherry Studio**、**Cline**、**Claude Desktop** 等支持接入 DeepSeek 或任意模型的标准 stdio MCP 客户端（无固定写盘路径，复制下方 JSON 粘贴至客户端 MCP 设置即可）：

```json
{
  "mcpServers": {
    "ottok": {
      "command": "ottok",
      "args": ["mcp", "--allow-dir", "/path/to/batch-files", "--data-level", "masked"]
    }
  }
}
```

---

## 4. 交付状态与验收基线（A0–A2）

| 阶段   | 交付内容                                                                                                                                                                                                | 状态             | 关键验收结果                                                                                                                              |
| ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| **A0** | `crates/core`：`path_guard`（非 Oracle `PathJail` + 特殊文件预拒）、`tool_registry`（4 级工具/Artifact/10 MCP 工具）、`ai_context`（3 级脱敏/15+ 凭据/空格与 CJK 路径剥离）、读时预算预览与有界目录扫描 | **已实现并验收** | 覆盖前缀欺骗、软链逃逸、FIFO/`/dev/null` 预拒、20 MiB 单行低内存截断、GBK 解码、`hasHeader: false` 防绕过与全级别凭据擦除                 |
| **A1** | `crates/cli`：`ottok mcp` 非阻塞 stdio 协议传输层、`DeadlineWatchdog`、线缆级响应与会话配额、首批 6 个只读工具                                                                                          | **已实现并验收** | 覆盖无授权拒启、`2024-11-05`/`2025-03-26` 协商、未初始化 `-32002`、`{"id": null}` `-32600`、输入帧 `-32600`、并发 `ping`、取消与 EOF 清理 |
| **A2** | `crates/cli`：补齐 `ottok_preview`、`ottok_search`、`ottok_reconcile`、`ottok_log_analyze` + 全量端到端与对抗审计                                                                                       | **已实现并验收** | 精确暴露 10 工具零写盘、`exportPath`/`exportDiffPath` 不可触发、并发会话配额原子扣减、取消零临时目录残留、`npm run check` 全绿通过        |
