# Changelog

All notable changes to **OttoK (`batch-toolkit`)** are documented in this file.

## [Unreleased]

### Fixed

- **桌面端 React 迁移 M0–M5 复核修复**：移除 `ModulePanel` 额外挂载的全局空态与不可达占位分支，恢复与 Vue 基线一致的空态表现；将浏览器模拟 IPC 改为按需动态导入，主入口不再内联模拟登录与租户数据；修正平台模板徽标字号、循环刷新动效的 `motion-reduce` 降级，并补齐 TSX 字号与动效红线门禁；修复自动切换租户被同账号刷新请求超车时未回写父状态的问题并补充回归用例。
- **CodeQL 安全告警清零**：固定 `ci.yml` / `release.yml` 全部第三方 GitHub Actions 至完整 commit SHA，并拆分 `usePlatformCredentials.ts` 中的 MFA 目标与密码暂存字段以彻底消除明文凭据污点告警（#3–#10）。
- **依赖安全升级**：通过 `package.json` `overrides` 将传递依赖 `minimatch`（>=11.0.8）与 `glob`（>=14.0.6）升级至修复版本，清零 npm Dependabot #1/#3/#4 告警。

### Changed

- 新增桌面端 React 迁移实施方案，记录九个工作台模块的迁移顺序、验收用例和回退步骤。当前版本继续使用 Vue。
- **桌面端 React 迁移 M0 工程基线**：接入 React 19 双入口（`react.html → src/main.tsx`、`dev:react` / `build:react` 输出 `dist-react`）、React 类型检查、TSX ESLint/Vitest 支持及 TSX 工程红线扫描，默认 Vue 入口与发布构建保持不变。
- **本地工具目录忽略**：在 `.gitignore` 增加 `.serena/`，避免 Serena 工作区元数据出现在未跟踪变更中。
- **测试防退化红线**：在 `AGENTS.md` 明确禁止为测试假绿而破坏或削弱业务逻辑与交互设计。

### Added

- **桌面端 React 迁移 M1 基础与任务偏好**：在独立 React 预览入口实现工作台根壳、侧栏/顶栏/状态横幅/空态、三态主题、快捷键、命令面板、快捷键速查、设置与清理二次确认、右侧活动抽屉拖拽及任务历史；接入 Zustand 单实例任务队列（按 `module + taskId` 校验迟到事件）与浏览器模拟 IPC 并发任务演示，保留全部既有本地存储键与偏好边界，默认 Vue 入口与构建保持不变。
- **桌面端 React 迁移 M2 首条完整链路**：迁移 `InspectPanel`、`InspectExtraTabs`、`ExplorePanel`、`SidecarPanel` 到 `src/features/{inspect,explore,sidecar}`，打通“打开/拖入文件 → 流式预检 → 异常行跳转高亮预览 → 导出报告”及“.chk 生成/核验/目录到达组验签”全链路；补齐浏览器模拟 IPC 的预检、预览、检索、schema、画像、目录巡检与 `.chk` 行为，保留物理行号、迟到响应丢弃、StrictMode 自动预检去重与按 `module + taskId` 上报进度。
- **桌面端 React 迁移 M3 文件处理**：迁移 `TransformPanel`（拆分 `TransformCleanTab` / `TransformSplitTab`）、`TransformAlignTab`、`FormatConvertTab`、`ReconcilePanel`、`MaskMockPanel` 到 `src/features/{transform,reconcile,maskMock}`，覆盖四个转换页签、分片与合并、列对齐与定长、JSON/.bin 互转与 Hex 预览、重复主键与金额容差对账、无表头脱敏与零命中提醒及仿真造数；拆分 `src/lib/ipcFileOps.ts` 作为 IPC 边界层，补齐 `src/lib/mockM3.ts` 浏览器模拟 IPC 行为并保留默认 Vue 入口不变。
- **桌面端 React 迁移 M4 运维与编排**：迁移 `RecipePanel` / `RecipeFlowPreview` / `CronToolsCard`、`LogAnalyzerPanel` / `LogSliceTraceTabs`、`BatchRenamePanel` 到 `src/features/{recipe,log,rename}`，覆盖多步流水线预览与执行、配方导入导出、Cron 推演与跨日批处理窗口重叠检查、大日志流式诊断/时间窗切片/TraceId 链路提取、批量重命名防抖预览/冲突拦截/执行与一键撤销；补齐 `src/lib/mockM4.ts` 浏览器模拟 IPC 行为并接入 `ModulePanel` 与 `App` 路由，保留默认 Vue 入口不变。
- **桌面端 React 迁移 M5 平台**：迁移 `PlatformLinkModal`、`PlatformLoginForm`、`PlatformTemplatesTab`、`PlatformTransferTabs` 到 `src/features/platform/`，复用 `platformActions.ts` 接入登录与 TOTP MFA、钥匙串凭据清除、租户切换与旧租户缓存/文件 ID 清理、模板分页搜索与契约导出、断点续传分片直投（按 `module + taskId` 回传进度与结束）、错误行下载并自动在浏览检索页打开；拆分 `usePlatformCredentials`（切换地址/账号、取消记住密码、MFA 取消时作废在途响应，密码不写入持久化状态）与 `src/lib/mockPlatform.ts` 浏览器模拟 IPC（仅内存保存模拟凭据），默认离线零平台请求，保留默认 Vue 入口不变。
- **CI 安全与治理门禁补齐**：新增 CodeQL（`javascript-typescript` + `actions`）、PR 级 `dependency-review`（拦截高危漏洞与 GPL/AGPL/SSPL 传染协议）、`cargo-audit`、`pr-title-lint`（Conventional Commits）、`changelog-check`（强制更新 `CHANGELOG.md`）与发版 SLSA Build Provenance 溯源证明。
- **社区与契约基线**：补齐 `.github/SECURITY.md`、`.github/CODEOWNERS`、`.github/PULL_REQUEST_TEMPLATE.md`、`CONTRIBUTING.md`，以及 `crates/core/tests/sidecar_contract.rs` 跨仓 `.chk` 契约黄金测试。

### Changed

- **CI 权限与并发收口**：`ci.yml` 显式声明 `permissions: contents: read`、全 job `timeout-minutes` 与 PR-only `cancel-in-progress`，并关闭检出凭据持久化。
- **自动合并与分支保护**：`main` 分支 Ruleset 升级为强制 PR + Squash + 状态检查保护，并配置仅限仓库所有者触发的自动合并与合并后自动删分支。

### Fixed

- **多文件原子输出事务与路径守卫安全加固（Q15 / Q16 / Q21 / Q24）**：
  - `AtomicOutputFile` 与 `OutputTransaction` 拒绝覆盖已有目录、符号链接与特殊文件，备份清理失败显式返回可恢复路径；
  - 将分片、合并、脱敏、gzip 压缩/解压、转码与造数的数据文件及伴随 `.chk` 清单统一纳入同一输出事务提交/回滚；
  - `ensure_distinct_io_paths` 先预检特殊文件（杜绝 FIFO 命名管道阻塞），Unix 采用零句柄 `(dev, ino)`、Windows 采用 `same-file` 物理文件实体识别。
- **高基数热点主键流式对账与差异行号治理（Q18 / Q19 / Q22 / Q23）**：
  - 普通精确模式采用 64 路二级值指纹分区与零嵌套 `AmtBucket::Single`，金额容差模式采用磁盘外部归并排序 + k 路最小堆流式双指针匹配，20 万 vs 20 万热点主键峰值 RSS 均压至 32 MiB 以内；
  - 重复记录差异输出不重复的真实物理行号，超过 64 条采样上限后输出显式聚合明细，绝不重复填充同一行号。
- **平台联动凭据与租户切换异步状态隔离（Q17 / Q20 / Q25 / Q26）**：
  - 统一 `authEpoch` 与 `hydrateSeq` 请求版本控制，切换平台地址/账号或取消记住密码时立即清空旧凭据并丢弃在途过期响应（含 MFA 状态）；
  - 切换租户与登出时完整清空旧租户模板、分页、上传目标、`resumeFileId`、`errorFileId`、搜索定时器与提示反馈。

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
