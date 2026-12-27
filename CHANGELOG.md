# Changelog

All notable changes to **OttoK (`batch-toolkit`)** are documented in this file.

## [Unreleased]

### Fixed

- **CodeQL 安全告警清零**：固定 `ci.yml` / `release.yml` 全部第三方 GitHub Actions 至完整 commit SHA，并消除 `usePlatformCredentials.ts` 布尔偏好写入的明文凭据污点误报。
- **依赖安全升级**：通过 `package.json` `overrides` 将传递依赖 `minimatch`（>=11.0.8）与 `glob`（>=14.0.6）升级至修复版本，清零 npm Dependabot #1/#3/#4 告警。

### Changed

- **测试防退化红线**：在 `AGENTS.md` 明确禁止为测试假绿而破坏或削弱业务逻辑与交互设计。

### Added

- **CI 安全与治理门禁补齐**：新增 CodeQL（`javascript-typescript` + `actions`）、PR 级 `dependency-review`（拦截高危漏洞与 GPL/AGPL/SSPL 传染协议）、`cargo-audit`、`pr-title-lint`（Conventional Commits）、`changelog-check`（强制更新 `CHANGELOG.md`）与发版 SLSA Build Provenance 溯源证明。
- **社区与契约基线**：补齐 `.github/SECURITY.md`、`.github/CODEOWNERS`、`.github/PULL_REQUEST_TEMPLATE.md`、`CONTRIBUTING.md`，以及 `crates/core/tests/sidecar_contract.rs` 跨仓 `.chk` 契约黄金测试。

### Changed

- **CI 权限与并发收口**：`ci.yml` 显式声明 `permissions: contents: read`、全 job `timeout-minutes` 与 PR-only `cancel-in-progress`，并关闭检出凭据持久化。
- **自动合并与分支保护**：`main` 分支 Ruleset 升级为强制 PR + Squash + 状态检查保护，并配置仅限仓库所有者触发的自动合并与合并后自动删分支。

## [0.3.0] - 2026-12-26

### Added

- **分隔符与定长文件对齐及按列分组拆分引擎 (`crates/core/src/align.rs`)**：
  - 流式分隔符列数对齐修复：缺列补空分隔符/自定义填充值，多列支持合并至末列或截断，原子落盘。
  - 定长文件字段级检测与对齐修复：支持 UTF-8 与 GBK/GB18030 精确字节宽（中文 2B），左/右补齐与不切碎多字节字符的安全截断，以及「定长 ↔ 分隔符」流式互转。
  - 按指定列值流式分组拆分（带 LRU 句柄池防文件描述符耗尽，自动保留表头）。
- **运维大日志分析与二分切片引擎 (`crates/core/src/log_ops.rs`)**：
  - 单遍流式诊断：分钟级 `ERROR`/`WARN`/`INFO` 尖峰分布、多行异常栈提取与指纹归一化 TOP-N 排行。
  - O(log N) 文件字节二分时间窗切片：几十 GB 有序日志毫秒级定位起止偏移并流式导出。
  - 多行事件级 `traceId` / `jobInstanceId` / 线程名链路抽丝（命中即保留完整堆栈）。
- **批量文件重命名引擎 (`crates/core/src/rename.rs`)**：
  - 支持模板（`{name}`/`{date}`/`{seq:03}`/`{ext}`）、查找替换（含正则）、前缀/后缀、大小写规范与扩展名过滤，Dry-Run 预览冲突拦截、两阶段安全落盘与一键撤销回滚。
- **JSON / JSONL ↔ CSV 与无换行纯定长 `.bin`/`.dat` 互转及 Hex 预览 (`crates/core/src/format_convert.rs`)**：
  - JSONL / JSON 数组 → CSV（支持嵌套对象点号 `a.b` 扁平化与自动列头推断）及 CSV → JSONL / JSON 数组（支持数值/布尔类型推断，保留前导零编号为字符串）。
  - 无换行符纯定长 `.bin` / `.dat` ↔ 分隔符流式互转（UTF-8 / GBK 精确字节宽）与 O(1) 偏移十六进制 Hex 预览器（含魔数识别）。
- **CLI 与桌面端全面接入**：新增 `ottok align`、`fixed-check`、`fixed-convert`、`split-column`、`json-to-csv`、`csv-to-json`、`bin-convert`、`hex-preview`、`log-analyze`、`log-slice`、`log-trace`、`rename` 12 个子命令，桌面端新增「大日志分析（⌘8）」、「批量重命名（⌘9）」及「清洗转码」内嵌对齐、分组拆分、格式互转与 Hex 预览面板。

## [0.2.0] - 2026-12-26

### Added

- **可选 OtterFlow 平台联动与 `ottok://` 深链**：桌面端按需直连 `batch-platform`（内存 `CookieJar`、同步 `FileTemplate` 转 Schema、4 MiB 流式断点分片直投、原子下载错误行 CSV），保持 `crates/core` 与 `crates/cli` 100% 纯离线。

## [0.1.0] - 2026-12-25

### Added

- **Single-Core Streaming Engine (`crates/core`)**:
  - Smart file sniffing (line endings, UTF-8 BOM, delimiter, fixed-width byte length, paired `.chk`).
  - Streaming structural inspection with `SparseLineIndex` (O(1) seek for GB-scale files), column rules validation, and exact `i128` decimal totals.
  - `file-sidecar-manifest-v1` / `dispatch-sidecar-manifest-v1` `.chk` generation & verification (mandatory `SHA-256`, rejects `MD5` and path traversal) + directory batch verification.
  - Paginated & tail preview, streaming search & export, bad-row cleaning (`.clean`/`.bad`), BOM/EOL normalization, streaming split & merge.
  - Offline dual-file reconciliation with composite keys, ignored columns, amount tolerance, 128-bit fast row fingerprinting, and automatic 16-way external hash-partition fallback for >2M keys.
  - Offline multi-column masking, synthetic big-file generator with injectable bad rows, charset detection & transcoding (`GB18030`/`GBK`/`UTF-16` → `UTF-8`), zero-temp `.gz` inspect/compress/decompress, JSONL inspection, `.ottok-schema.json` contract & trailer verification, `.ottok-recipe.json` pipeline runner, column data profiling, and parallel multi-core directory inspection.
- **`ottok` CLI (`crates/cli`)**: 24 offline subcommands with structured JSON output and graceful pipe handling.
- **Tauri 2 Desktop Workbench (`src-tauri` + `src/`)**:
  - 3-group · 7-module Apple HIG desktop layout with atomic zero-flicker light/dark theme switching, `⌘K` command palette, Cron & 24h batch window overlap tools, `FileTemplate` JSON export, TenantPackage preset, and ArrivalGroup summary export.
  - Multi-menu concurrent task queue (`useTaskQueue`), lazy-mounted KeepAlive panels, bounded Rust concurrency limiter (`2..=4`), and concurrent output-path write guard.
  - Optional in-app one-click `ottok` CLI PATH installer/uninstaller (bundled inside release installers), strict CSP, `.chk` file association, reveal-in-Finder/Explorer, UI preference persistence, and global error recovery boundary.
