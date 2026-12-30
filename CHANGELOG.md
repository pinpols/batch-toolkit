# Changelog

All notable changes to **OttoK (`batch-toolkit`)** are documented in this file.

## [Unreleased]

### Changed

- **平台模板深链定位（Q5）**：按 `templateCode` 从第一页搜索并高亮匹配模板。已登录服务与深链指定的服务器不同时，不向当前连接发送目标模板编码。
- **Rust Edition 2024 迁移**：根 workspace（`crates/core`、`crates/cli`）与独立 `src-tauri` 均从 Edition 2021 迁移至 Edition 2024；按 Rust `1.101.0` 的 2024 格式化风格重排导入并应用 clippy 建议的 let-chain 条件合并（无功能语义变更）。两套 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 与 `cargo test` 全部通过，两份 `Cargo.lock` 未修改。
- **构建与类型工具链升级**：Node 固定 `26.15.1`（`.node-version` / `.nvmrc`，CI 与 Release 统一读取版本文件），`@types/node` 升至 `26.6.12`；前端成对升级 Vite `8.4.6` 与 `@vitejs/plugin-react` `6.4.0`；根 TypeScript 升至 `6.0.3` 并移除 `tsconfig.json` 已废弃的 `baseUrl`，`typescript-eslint` 升至 `8.79.0`，同时在 `tools/ts7` 独立锁文件固定 TypeScript `7.1.2` 作为 CI 并行类型对照（不加入根依赖）；`lucide-react` 单独升级至 `1.96.0`（现有图标导入无需改名）；Rust 固定 `1.101.0`（`rust-toolchain.toml` 与两条工作流一致，仍保留 Edition 2021）；GitHub Actions `checkout` / `setup-node` 固定至 `v7.0.1` / `v7.2.0` 完整 SHA。
- **AI 接入架构收敛为纯本地 stdio `ottok mcp`（文档对齐）**：在 `docs/AI_INTEGRATION.md`、`AGENTS.md`、`docs/PRD.md`、`docs/ENGINEERING.md` 与 `README.md` 明确纯本地 stdio `ottok mcp`（A0–A2）为唯一官方 AI 集成路径，记录桌面端不内置 LLM 客户端与模型 API Key 管理的架构决策，并统一桌面端离线优先与单一可选平台开关（`platformEnabled=false`）边界及 Claude Code / Antigravity / 通用 MCP（JSON）与 Codex（TOML / `codex mcp add`）宿主配置示例。
- **桌面端正式切换至 React 19（M6 收官）**：主分支默认入口 `index.html` 正式切换至 `src/main.tsx`（React 19 + TypeScript + Tailwind CSS v4 + Zustand），彻底移除全部 Vue 3 遗留源码、双入口临时配置及 67 个 Vue 生态依赖包，生产产物 `dist/` 与依赖树零 Vue 残留；同步更新 `AGENTS.md`、`README.md`、`docs/ENGINEERING.md`、`docs/UI_DESIGN_STANDARDS.md` 与 `docs/REACT_MIGRATION.md`。经全量加固的 Vue 3 最终维护版作为最新冻结分支归档在 `archive/vue-final`（原始标签 `baseline/vue-final` 保持不变）。
- **CI 权限与并发收口**：`ci.yml` 显式声明 `permissions: contents: read`、全 job `timeout-minutes` 与 PR-only `cancel-in-progress`，并关闭检出凭据持久化。
- **自动合并与分支保护**：`main` 分支 Ruleset 升级为强制 PR + Squash + 状态检查保护，并配置仅限仓库所有者触发的自动合并与合并后自动删分支。
- **本地工具目录忽略**：在 `.gitignore` 增加 `.serena/`，避免 Serena 工作区元数据出现在未跟踪变更中。
- **测试防退化红线**：在 `AGENTS.md` 明确禁止为测试假绿而破坏或削弱业务逻辑与交互设计。

### Added

- **pstack 验证方法试点与取消/竞态回归（`OT-01`~`OT-04`）**：新增 `docs/PSTACK_PILOT.md` 并在 `docs/ENGINEERING.md` 登记，记录同一合成文件跨 CLI/MCP/Desktop `.chk` 验签证据与维持 0 项目技能的结论；在 `crates/core/src/inspect.rs`、`src/features/inspect/InspectPanel.react.test.tsx` 与 `src/features/sidecar/SidecarPanel.react.test.tsx` 补齐 5 项流式扫描取消与 `useScopedVersion` 切文件防旧结果回写回归测试。
- **MCP 一键配置、自检与桌面端「AI 接入 (MCP)」离线向导**：
  - `crates/core/src/mcp_setup.rs` 新增零网络共享配置与自检引擎：支持 **Claude Code**（`claude-code`）、**Codex**（`codex`）、**Antigravity**（`antigravity`，仅用户级 `~/.gemini/config/mcp_config.json`）与 **通用 MCP (JSON)**（`generic-json`，仅生成/复制标准 `mcpServers` JSON，不自动写盘，适用于 Cherry Studio / Cline / Claude Desktop 等可接 DeepSeek 或任意模型的标准客户端），内置最小权限校验（强制非空 `--allow-dir` 拒绝 `--unrestricted-paths`）、安全 `.bak` 备份 + 原子合并（JSON 保留兄弟字段、Codex TOML 保留注释与其他表、遇非法 JSON 或内联 TOML 表 fail-closed 拒绝覆盖）、幂等卸载，以及真实拉起本地 stdio 子进程校验 `2024-11-05` 握手与 10/10 工具清单的 Doctor 自检。
  - `crates/cli` 新增 `ottok mcp setup`（默认 dry-run 预览、`--apply` 写入）、`ottok mcp uninstall`、`ottok mcp status` 与 `ottok mcp doctor` 子命令（均支持 `--json`）。
  - 桌面端「设置」弹窗新增纯离线 **`AI 接入 (MCP)`** 标签页（零联网、不内置 LLM）：支持行内一键安装 `ottok` CLI、系统目录选择与本地持久化、三态脱敏等级切换、4 宿主（`Claude Code` / `Codex` / `Antigravity` / `通用 MCP (JSON)`）与作用域实时配置预览、复制、一键写入（回显 `.bak` 路径，`generic-json` 仅复制不写盘）、卸载与 Doctor 自检。
- **纯本地 stdio MCP 服务 `ottok mcp` 与 A0 共享安全基础层（A0–A2）**：
  - `crates/core` 零网络下沉共享基础原语：新增无存在性 Oracle 的组件级路径围栏 `PathJail` 与特殊文件打开前拦截（`path_guard.rs`）、四级 `ToolAccessLevel` + 强类型 `ArtifactKind` 工具注册表（`tool_registry.rs`，注册全部 17 个核心工具并严格限定 MCP 仅暴露 10 个只读/受控临时空间分析工具）、三级 `DataAccessLevel`（`METADATA`/`MASKED`/`RAW`）统一脱敏与跨平台空格/CJK 路径剥离引擎（`ai_context.rs`，15+ 类凭据/密钥全级别强制擦除、`Masked` 表头感知列掩码与敏感数值统计防还原），以及读时流式预算预览（`preview_lines_budgeted` / `preview_tail_budgeted`）与有界目录扫描（`inspect_directory_bounded` / `verify_directory_chk_bounded`）；同步补齐 `sniff`、`profile`、`search` 对 GB18030/GBK/Windows-1252 中文文件的编码感知解码支持，并将 `BudgetedPreview.start_line` 收敛为 `Option<u64>` 以避免大文件尾读返回误导行号。
  - `crates/cli` 新增纯标准库零网络依赖的 `ottok mcp` 子命令（`crates/cli/src/mcp/`）：暴露精确 10 个非写盘分析工具（`ottok_sniff`、`ottok_inspect`、`ottok_inspect_dir`、`ottok_profile`、`ottok_preview`、`ottok_search`、`ottok_chk_verify`、`ottok_chk_verify_dir`、`ottok_reconcile`、`ottok_log_analyze`，强制禁止 `exportPath`/`exportDiffPath`），支持 `2024-11-05` 协议协商（兼容 `2025-03-26` 降级）、非阻塞并发工作池、`DeadlineWatchdog` 超时守护、`notifications/cancelled` 与 `stdin` EOF 清理、线缆级 `--max-response-bytes` / 原子 CAS `--max-session-bytes` 配额、输入帧上限与完整端到端测试（`crates/cli/tests/mcp_e2e.rs`）。
- **桌面端 React 19 工作台全量落地（M0–M5）**：完成工作台根壳与布局、Zustand 单实例并发任务队列、三态主题与快捷键、九大业务模块（文件预检、清单验签、浏览检索、清洗转码、离线对账、脱敏造数、流程编排、大日志分析、批量重命名）及 OtterFlow 平台联动（登录/MFA、钥匙串、租户切换、模板分页、断点分片直投、错误行排障）的完整 React 实现与自动化测试覆盖；浏览器模拟 IPC 按需动态加载，主入口零内联模拟数据。
- **统一文件版本与执行版本守卫（`useScopedVersion`）**：根层引入递增 `fileVersion` 并统一透传全量文件级面板，确保同路径文件改写后重开立即刷新元数据与预览，切换输入或重跑失败时立即作废旧报告与导出能力；`ReconcilePanel` 增加 `rightFileVersion` 防止重选同路径右侧文件时旧报告复活。
- **TypeScript AST IPC 边界门禁与安全红线加固**：`scripts/ipc-boundary-check.mjs` 引入 TypeScript AST 污点引擎，全面拦截 `@tauri-apps/*` 间接/动态/绑定/类继承/全局对象绕过；`scripts/check-standards.mjs` 将 `dangerouslySetInnerHTML` / `innerHTML` 设为不可豁免安全红线并增加 TSX 字号（≥ 11px）与 `motion-reduce` 动效门禁。
- **CI 安全与治理门禁补齐**：新增 CodeQL（`javascript-typescript` + `actions`）、PR 级 `dependency-review`（拦截高危漏洞与 GPL/AGPL/SSPL 传染协议）、`cargo-audit`、`pr-title-lint`（Conventional Commits）、`changelog-check`（强制更新 `CHANGELOG.md`）与发版 SLSA Build Provenance 溯源证明。
- **社区与契约基线**：补齐 `.github/SECURITY.md`、`.github/CODEOWNERS`、`.github/PULL_REQUEST_TEMPLATE.md`、`CONTRIBUTING.md`，以及 `crates/core/tests/sidecar_contract.rs` 跨仓 `.chk` 契约黄金测试。

### Fixed

- **Windows Rust CI 与 MCP E2E 稳定性修复**：将 `crates/core/src/mcp_setup/tests.rs` 中仅 Unix 测试使用的 `Instant` 与 `mcp_analysis_tools` 导入加上 `#[cfg(unix)]`，修复 `Rust Core & CLI (windows-latest)` 在 `cargo clippy --all-targets -- -D warnings` 下的 `unused_imports` 失败；将依赖 Unix 尾空格路径语义的目录测试标记为 `#[cfg(unix)]`，并为 `mcp_e2e` 中重复调用的非法工具检查使用递增请求 ID，消除并发请求 ID 复用导致的偶发失败。
- **MCP / Core / 桌面端超宽表头、流式画像预算与凭据脱敏解耦加固（PR #21 复审收尾）**：
  - **超宽表流式画像与错位行统计修复（`crates/core/src/profile.rs`）**：流式字段解析替换每行全量分配并设置 `MAX_PROFILE_COLUMNS = 1024`，70,001 列超宽 CSV 峰值 RSS 由 **61.67 MiB 压降至 7.94 MiB**；修复不规则（jagged）CSV 后置新增列与缺列行的 `emptyCount` / `emptyRate` 漏算，确保全列满足 `emptyCount + nonEmptyCount == totalRows` 不变量。
  - **资源预算与凭据脱敏彻底解耦（`crates/core/src/ai_context.rs`、`crates/cli/src/mcp/tools.rs`）**：表头分类与行脱敏全部流式化并支持 >1,024 列与 512 KiB 表头探测，表头超限时自动触发 `fail_closed_from_col` 闭环擦除；>256 字节超长表头先对完整未截断表头做凭据/PII 分类再以 SHA-256 短哈希消歧截断，避免同名碰撞与 `Raw`/`Masked` 凭据列漏检。
  - **线缆响应预算结构化完整性（`crates/cli/src/mcp/mod.rs`）**：字符串截断改为显式自由文本白名单，严禁截断 `sha256` / `checksumValue` / `fileName` 等结构化与密码学字段；完整结构化载荷超出 `--max-response-bytes` 时显式返回 `isError: true`（`RESPONSE_BUDGET_TOO_SMALL`）且线缆帧严格不超限。
  - **截断画像 DTO 与桌面端局部模板导出拦截（`FileProfileReport`、`src/lib/fileTemplate.ts`、`ProfileTab.tsx`、`InspectExtraTabs.tsx`）**：向 `FileProfileReport` 暴露 `omittedColumns` / `truncatedHeaders`（与 `dto_contract.rs` 对齐），桌面端展示截断告警并禁用不完整 `FileTemplate` 草案导出，同时对规范化后的重复字段名自动消歧。
- **桌面端异步状态一致性与真机细节修复**：修复跨文件 `A → B → A` 迟到搜索回写、对账 `B → C → B` 路径切回导致旧报告复活、对账重跑失败后仍可导出旧报告、`.chk` 关联数据文件识别失败保留清单元数据、Escape 弹窗层级冒泡、平台空租户徽标显示、`BatchRenamePanel` 预览与执行快照漂移、上传任务独立 `'platform'` 槽位隔离，以及真机实测发现的 `UiBadge` 长路径旁折行问题。
- **CodeQL 安全告警清零**：固定 `ci.yml` / `release.yml` 全部第三方 GitHub Actions 至完整 commit SHA，并拆分 `usePlatformCredentials.ts` 中的 MFA 目标与密码暂存字段以彻底消除明文凭据污点告警（#3–#10）。
- **依赖安全升级**：升级 `src-tauri` 的 `rsa` 依赖至 `0.10.0`（消除 Dependabot #5 / RUSTSEC-2023-0071 Marvin Attack 告警并补齐混合加密随机性与非法公钥单测）；通过 `package.json` `overrides` 将传递依赖 `minimatch`（>=11.0.8）与 `glob`（>=14.0.6）升级至修复版本，清零 npm Dependabot #1/#3/#4 告警。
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
