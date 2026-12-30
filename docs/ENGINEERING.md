# OttoK（`batch-toolkit`）工程规范与集成指南

本文档规定 `batch-toolkit` 的目录边界、编码规范、本地检查命令与 CI/CD 集成机制。

开发工具试点和当前任务见 [OttoK 开发验证试点派工单](PSTACK_PILOT.md)。

桌面端已于 M6 正式完成向 **React 19 + TypeScript + Tailwind CSS v4 + Zustand** 的主线切换；历史迁移过程、真机验收记录与回退基线见 [React 迁移实施方案](REACT_MIGRATION.md)，最新冻结的 Vue 3 维护分支保留在 `archive/vue-final`。

## 1. 仓库骨架与模块边界

```text
batch-toolkit/
├── Cargo.toml                  # Rust Workspace（crates/core + crates/cli，含统一 lint 配置）
├── rustfmt.toml                # Rust 格式化规范
├── clippy.toml                 # Rust Clippy 复杂度阈值
├── package.json                # 前端依赖与统一检查脚本（npm run check）
├── eslint.config.js            # ESLint Flat Config（React 19 + React Hooks + TypeScript + Prettier）
├── .prettierrc.json            # Prettier 格式化规范
├── .editorconfig               # 跨编辑器缩进与换行符规范
├── .githooks/pre-commit        # 本地提交前检查脚本
├── .github/workflows/
│   ├── ci.yml                  # PR / main 分支自动化质量门禁
│   └── release.yml             # v* Tag 触发多平台桌面端安装包 + CLI 二进制发布
├── scripts/
│   ├── check-standards.mjs     # 工程红线、设计令牌、安全与 Rust 生产安全静态门禁
│   └── ipc-boundary-check.mjs  # TypeScript AST 污点分析 IPC 边界守卫
├── docs/
│   ├── PRD.md                  # 产品需求规格
│   ├── ROADMAP.md              # 三阶段实施路线图
│   ├── RUST_STANDARDS.md       # Rust 流式引擎与安全规范
│   ├── UI_DESIGN_STANDARDS.md  # UI 设计语言与交互规范
│   ├── REACT_MIGRATION.md      # React 19 迁移与真机验收记录
│   ├── AI_INTEGRATION.md       # AI 接入与 ottok mcp 技术实施方案
│   └── ENGINEERING.md          # 本工程规范文档
├── crates/
│   ├── core/                   # 纯 Rust 流式引擎（唯一业务逻辑层，禁止依赖 Tauri / UI）
│   └── cli/                    # 薄 CLI 适配层（仅参数解析、调用 core、格式化输出与退出码）
├── src-tauri/                  # Tauri 2 原生壳（仅做 IPC 绑定、对话框/事件桥接）
└── src/                        # React 19 + TypeScript + Tailwind CSS v4 + Zustand 桌面端
    ├── app/                    # App 根壳、Workbench 编排、ModulePanel 与 ErrorBoundary
    ├── features/               # 按业务域拆分的九大功能模块与平台联动面板
    ├── components/             # 布局组件（layout/）、全局弹窗与通用基础控件（ui/）
    ├── hooks/                  # 主题、偏好、快捷键、桌面事件、任务生命周期与 useScopedVersion
    ├── stores/                 # Zustand 单实例任务队列（taskQueue.ts）
    ├── lib/                    # 纯工具函数、Tauri IPC 封装层（ipc*.ts）与浏览器按需模拟层
    └── types/                  # 与 Rust serde 对齐的 TypeScript 类型定义（toolkit/ops/platform）
```

### 架构边界约定

- **核心下沉与零网络红线**：所有文件 IO、流式扫描、摘要计算、分片、转码、路径围栏（`PathJail`）、MCP 脱敏引擎（`ai_context`）与工具注册（`tool_registry`）必须位于 `crates/core`，且提供单元测试；`crates/core` 与 `crates/cli`（含纯本地 stdio 的 `ottok mcp`）严禁引入任何网络或数据库依赖。
- **桌面端离线优先与单一可选平台外联边界**：`src-tauri` 默认零自动网络请求，仅允许用户手动触发的应用更新检查（`cmd_check_app_update`）与单一默认关闭开关 `platformEnabled=false`（经 `platform_client` 按需直连 `batch-platform`，会话 Cookie 仅驻内存）；桌面端不内置 LLM 客户端或模型凭据，AI 接入统一走纯本地 stdio `ottok mcp`（默认 `--data-level masked`，显式 `--data-level raw` 仍强制脱敏凭据/令牌；细则见 [AI 接入规范](AI_INTEGRATION.md)）。
- **薄适配层**：`crates/cli` 与 `src-tauri` 不得编写核心校验算法；`src-tauri` 对外命令命名统一使用 `cmd_*` 前缀。
- **前端解耦**：React 组件与 Hook 禁止直接散落调用 `@tauri-apps/*` 任意原生 API 或访问 `__TAURI*` 全局对象，统一经由 `src/lib/ipc.ts` / `src/lib/ipcOps.ts` / `src/lib/ipcPlatform.ts` / `src/lib/ipcFileOps.ts` 封装调用，并由 `scripts/ipc-boundary-check.mjs` 的 AST 污点门禁强制拦截绕过行为；类型统一维护在 `src/types/{toolkit,ops,platform}.ts`。
- **前后端序列化对齐**：Rust DTO 统一标注 `#[serde(rename_all = "camelCase")]`，与 TypeScript 字段一一对应。

### 架构权衡与演进触发条件

以下设计是面向当前 9 大离线模块规模的有意权衡（防止过早抽象）；仅在触发右侧明确阈值时按对应路径演进：

| 观察点                                     | 当前现状                                                                                         | 演进触发条件与目标方案                                                                      |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------- |
| `App → Workbench → ModulePanel` Props 透传 | 9 个模块的 `filePath`、`fileVersion`、任务回调与通知逐层显式下传，依赖清晰、单测易 mock          | 扩展到 15+ 模块或引入多标签页时，将文件上下文与通知总线收敛至轻量 Zustand Store             |
| 单激活文件模型                             | 全局一次绑定一个活动 `filePath`（对账右侧文件在面板内独立选择）                                  | 需要「多文件 Tab 工作区 / 左右分屏对比」时，升级为 `TabSession[]` 会话模型                  |
| 前后端 IPC 契约维护                        | `src/lib/ipc*.ts` + `src/types/*.ts` 与 Rust `cmd_*` 手写维护，由 `dto_contract.rs` 守护字段一致 | 若 `cmd_*` 命令数量翻倍且维护成本显著上升，可评估引入 `tauri-specta` 自动生成强类型 TS 绑定 |
| 前端打包与大列表渲染                       | 生产主包约 615 kB（gzip 166 kB）本地秒开；预览走 Rust 后端流式分页，DOM 轻量                     | 引入大型图表/富编辑器或单页展示上万行差异时，按模块引入 `React.lazy` 拆包或虚拟滚动         |

---

## 2. 编码与提交规范

### Rust 规范

- 统一通过 `cargo fmt` 格式化（4 空格缩进、最大行宽 100、LF 换行）。
- 必须通过 `cargo clippy --all-targets -- -D warnings`，零警告合入。
- `crates/core` 禁止在生产代码中对外部输入使用 `.unwrap()` / `.expect()`，错误统一通过 `thiserror` 向上传播。
- 所有文件处理函数必须采用流式缓冲读写（`BufReader` / `BufWriter`），禁止将整文件读入内存。

### 前端（React 19 + TypeScript）规范

- 严格 TypeScript（`strict: true`），禁止隐式/显式 `any`，禁止 `@ts-ignore` / `@ts-nocheck`。
- 统一使用 `Prettier`（单引号、无分号、100 列宽）与 `ESLint`（Flat Config + `eslint-plugin-react-hooks`），提交前零错误、零警告。
- 样式统一基于 Tailwind CSS v4 + CSS 变量主题令牌与 `src/components/ui/` 基础控件，不使用内联硬编码色值，严禁 `dangerouslySetInnerHTML` / `innerHTML`（不可豁免）。
- 业务面板异步操作必须通过 `useScopedVersion`（文件版本）与执行版本号双守卫，防止切文件、同路径重开或重复执行时的过期结果覆盖与陈旧报告导出。

### Git Commit 规范

遵循 [Conventional Commits](https://www.conventionalcommits.org/)：

- `feat(core|cli|ui|tauri): ...` — 新功能
- `fix(core|cli|ui|tauri): ...` — 缺陷修复
- `refactor(...): ...` — 重构
- `test(...): ...` — 测试补充
- `docs(...): ...` — 文档更新
- `chore(...): ...` — 工程配置、依赖与 CI/CD 变更

---

## 3. 本地开发与全量校验

### 启用本地 Git Pre-commit Hook（推荐）

```bash
git config core.hooksPath .githooks
```

### 一键全量校验（与 CI 门禁完全一致）

```bash
npm run check
```

也可按模块拆分执行：

```bash
# 前端：红线/AST IPC 门禁 + 格式化 + ESLint + TypeScript 类型检查 + Vitest 单测 + Vite 构建
npm run check:fe

# TypeScript 7 并行对照（独立私有锁文件，不加入根依赖）
npm ci --prefix tools/ts7 && npm --prefix tools/ts7 run typecheck

# Rust Core & CLI：fmt + clippy (-D warnings) + cargo test
npm run check:rs

# Tauri 原生壳：fmt + clippy (-D warnings) + cargo test
npm run check:tauri
```

自动修复格式化与可自动修复的 Lint 问题：

```bash
npm run format && npm run lint:fix && cargo fmt --all && cargo fmt --manifest-path src-tauri/Cargo.toml
```

---

## 4. CI/CD 集成体系

1. **PR / Push 质量门禁（`.github/workflows/ci.yml`）**
   - `frontend`：在 Ubuntu 上执行 `npm ci`、`tools/ts7` TypeScript 7 并行检查与 `npm run check:fe`。
   - `rust-core-cli`：在 Ubuntu 上执行 `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。
   - `tauri-check`：在 Ubuntu（安装 WebKit 系统依赖）与 macOS 上验证 `src-tauri` 的 `fmt` 与 `clippy`。
2. **版本发布流水线（`.github/workflows/release.yml`）**
   - 推送 `v*` Tag 时自动触发。
   - `build-tauri`：构建 macOS (aarch64 / x86_64)、Ubuntu、Windows 安装包并上传至 GitHub Release 草稿。
   - `build-cli`：并行构建 macOS (aarch64 / x86_64)、Linux (x86_64)、Windows (x86_64) 的 `ottok` 独立压缩包及 `.sha256` 校验文件并附带上传至同一 Release。
