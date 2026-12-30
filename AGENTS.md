# OttoK (`batch-toolkit`) Agent Guide

**OttoK**（桌面端 `OttoK` + 命令行 `ottok`）是 **OtterFlow** 批处理产品家族的**离线优先**大文件前哨工具箱，采用 **Rust (`crates/core` + `crates/cli`) + Tauri 2 (`src-tauri`) + React 19 + TypeScript + Tailwind CSS v4 + Zustand** 构建，与 `batch-platform` / `batch-console` 零后端强耦合，仅通过标准文件交接契约（如 `file-sidecar-manifest-v1` `.chk`）互通。历史 Vue 3 桌面端已作为最新冻结分支归档在 `archive/vue-final`（原始冻结标签 `baseline/vue-final`）。

> **维护规则**：本文件只保留不能从代码直接推断的不可违约红线、架构边界、常用命令与权威文档索引；详细规范沉淀在 `docs/` 对应文档中，不把临时任务流水账写入本文件。

---

## 1. 权威文档索引

| 文档                                                         | 权威范围                                                                                          |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| [`docs/PRD.md`](docs/PRD.md)                                 | 产品定位、与 `batch-platform`/`batch-console` 边界、六大业务模块需求、`.chk` 协议契约与非功能指标 |
| [`docs/ROADMAP.md`](docs/ROADMAP.md)                         | 六大业务模块的三阶段演进计划（Phase 0 / 1 / 2）与验收标准                                         |
| [`docs/RUST_STANDARDS.md`](docs/RUST_STANDARDS.md)           | Rust 流式引擎、错误处理、异步/取消、安全与测试规范                                                |
| [`docs/UI_DESIGN_STANDARDS.md`](docs/UI_DESIGN_STANDARDS.md) | OtterFlow 家族视觉语言一致性、Apple HIG 桌面端规范、主题令牌与交互范式                            |
| [`docs/ENGINEERING.md`](docs/ENGINEERING.md)                 | 目录边界、本地校验命令、Git Hooks 与 GitHub Actions CI/Release 流水线                             |
| [`docs/REACT_MIGRATION.md`](docs/REACT_MIGRATION.md)         | 桌面端 Vue → React 19 迁移实施记录、真机验收证据与 `archive/vue-final` 回退基线                   |
| [`docs/AI_INTEGRATION.md`](docs/AI_INTEGRATION.md)           | 纯本地 stdio `ottok mcp`（A0–A2，已实现验收）规范、路径围栏、三级数据与四级工具访问控制及流式预算 |

---

## 2. 常用校验命令

| 命令                                       | 用途                                                                                          |
| ------------------------------------------ | --------------------------------------------------------------------------------------------- |
| `npm run check`                            | 一键全量校验（FE + Rust Workspace + Tauri），与 CI 门禁一致                                   |
| `npm run check:fe`                         | 前端全量门禁：`check:standards` + `format:check` + `lint` + `typecheck` + `test:fe` + `build` |
| `npm run check:rs`                         | Rust Core & CLI：`cargo fmt --check` + `clippy -D warnings` + `cargo test`                    |
| `npm run check:tauri`                      | Tauri 原生壳：`cargo fmt --check` + `clippy -D warnings`                                      |
| `npm run format`                           | 自动格式化前端、配置文件与 Markdown                                                           |
| `cargo fmt --all`                          | 自动格式化 Rust Workspace                                                                     |
| `cargo run -p batch-toolkit-cli -- --help` | 运行本地 `ottok` CLI                                                                          |

---

## 3. 不可违约红线

### 3.1 架构与生态边界

- **离线优先 + 单一可选平台外联边界（Offline-First）**：`crates/core` 与 `crates/cli`（`ottok`，含纯本地 stdio 的 `ottok mcp`）**严禁引入任何网络请求或数据库连接依赖**，确保在完全断网的物理隔离环境中 100% 可用；桌面端 `src-tauri` 默认零自动外联（0 自动网络请求），仅允许用户手动点击触发的应用更新检查（`cmd_check_app_update`），以及单一默认关闭的显式外联开关 `platformEnabled=false`（用户主动开启「连接 OtterFlow 平台」后，经独立模块 `platform_client` 直连 `batch-platform`，会话 Cookie 仅驻内存）。桌面端**不内置** LLM 客户端或模型 API Key 管理；AI 接入统一通过纯本地 stdio 的 `ottok mcp` 服务外部宿主（Claude Code / Cursor / Codex / Antigravity），默认 `--data-level masked`，显式传入 `--data-level raw` 时仍强制脱敏所有凭据与令牌（细则见 [`docs/AI_INTEGRATION.md`](docs/AI_INTEGRATION.md)）。
- **单一核心源（Single Core）**：所有文件 IO、流式扫描、摘要计算、分片/合并、转码、对账、脱敏、造数算法**只能写在 `crates/core`**；`crates/cli`（`ottok`）与 `src-tauri` 只允许作为薄适配层（参数解析、进度桥接、错误转字符串）。
- **`.chk` 协议强约束**：对齐 `batch-platform` 的 `file-sidecar-manifest-v1` / `dispatch-sidecar-manifest-v1`——强制 `SHA-256`（拒绝 `MD5` 作为完整性证据）、严禁 `fileName` 包含 `..` / `/` / `\` 路径穿越。

### 3.2 Rust 编码红线（细则见 [`docs/RUST_STANDARDS.md`](docs/RUST_STANDARDS.md)）

- **恒定低内存（O(单行)）**：严禁对业务数据文件调用 `fs::read` / `fs::read_to_string` 整文件加载；所有读写必须使用带容量上限的 `BufReader` / `BufWriter` 流式处理，复用行缓冲区（`buf.clear()`），10GB+ 文件常驻内存目标 `< 32 MB`。
- **零 `unsafe` 与零生产 `unwrap`**：Workspace 强制 `unsafe_code = "forbid"`；生产代码禁止对外部输入/IO 使用 `.unwrap()` / `.expect()` / `panic!()` / `dbg!()` / `todo!()`，所有错误通过 `thiserror` 枚举结构化返回。
- **长任务必须支持进度与取消**：`crates/core` 所有全文件扫描/转换入口必须支持进度回调与 `CancelToken`（`Arc<AtomicBool>`）；`src-tauri` 耗时命令必须使用 `async fn` + `tauri::async_runtime::spawn_blocking`，禁止阻塞主线程。
- **零告警合入**：`cargo fmt --check` 与 `cargo clippy --all-targets -- -D warnings` 必须 0 告警通过。
- **前后端 DTO 对齐**：所有跨 IPC / CLI JSON 输出的 Rust 结构体统一标注 `#[serde(rename_all = "camelCase")]`，并与 `src/types/toolkit.ts` 保持一一对应。

### 3.3 前端、UI 与设计语言红线（细则见 [`docs/UI_DESIGN_STANDARDS.md`](docs/UI_DESIGN_STANDARDS.md)）

- **IPC 统一收口**：React 组件与 Hook 禁止直接调用 `@tauri-apps/*` 任意原生 API 或访问 `__TAURI*` 全局对象；统一经由 `src/lib/ipc*.ts` 封装层调用（由 `scripts/ipc-boundary-check.mjs` 的 TypeScript AST 污点门禁强制校验），类型统一定义在 `src/types/{toolkit,ops,platform}.ts`。
- **类型与安全**：严格 TypeScript（`strict: true`），禁止隐式/显式 `any`、禁止 `@ts-ignore` / `@ts-nocheck`、禁止 `dangerouslySetInnerHTML` / `innerHTML`（安全红线不可使用 `standards-allow` 豁免）、禁止遗留 `console.log`。
- **异步版本隔离**：所有文件级面板统一通过 `useScopedVersion`（文件版本 `fileVersion` + 执行序号）防止同路径重开、切文件或重复执行时的陈旧结果回写与过期报告导出。
- **设计语言一致性（OtterFlow + Apple HIG）**：
  - 颜色必须使用 `src/style.css` 定义的语义 CSS 变量（`var(--background)`、`var(--card)`、`var(--primary)` 等），**组件内禁止硬编码 `#hex` 色值**；
  - 必须同时完美支持**明亮 / 暗黑 / 跟随系统**三态主题（`useTheme` + `.dark` class）；
  - 正文与控件字号 **≥ 11px**，可交互命中区 **≥ 24×24px**，所有数值/行号/字节数/SHA-256 必须使用 `font-mono` + `.tabular`（等宽数字防跳动）；
  - 禁止无替代焦点环的 `outline: none`，遵循 `prefers-reduced-motion`（减弱动态效果时停止循环动效）。
- **代码与注释风格**：解释性注释使用中文；React 组件使用 PascalCase，自定义 Hook 使用 `useXxx`（放在 `src/hooks/` 或模块目录），全局状态仓库放在 `src/stores/`；单文件保持精简克制（避免单文件超过 600 行，超过及时拆组件/Hook）。

### 3.4 变更与交付守则

- 修改核心规范或架构边界时，同步更新 `AGENTS.md` 与对应 `docs/*.md`，避免文档与门禁脱节。
- 编辑前先核查 `git status`，保留用户已有改动，不做无关覆盖或清理。
- 每次提交前必须确保 `npm run check:fe` 与 `cargo fmt --check` / `clippy` / `test` 全绿。
- **严禁为了测试假绿而破坏或削弱业务逻辑与交互设计（红线）**：测试失败时必须先区分「真实业务/契约缺陷」与「旧测试未适配已确认的新版交互」；不得通过回退正常业务功能、放宽校验、删减需求或弱化断言来换取测试通过。
