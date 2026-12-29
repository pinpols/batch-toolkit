# OttoK（`batch-toolkit`）工程规范与集成指南

本文档规定 `batch-toolkit` 的目录边界、编码规范、本地检查命令与 CI/CD 集成机制。

桌面端框架切换的分批任务、测试对照与回退步骤见 [React 迁移实施方案](REACT_MIGRATION.md)。切换完成前，主线仍按下述 Vue 工程规范执行。

## 1. 仓库骨架与模块边界

```text
batch-toolkit/
├── Cargo.toml                  # Rust Workspace（crates/core + crates/cli，含统一 lint 配置）
├── rustfmt.toml                # Rust 格式化规范
├── clippy.toml                 # Rust Clippy 复杂度阈值
├── package.json                # 前端依赖与统一检查脚本（npm run check）
├── eslint.config.js            # ESLint Flat Config（Vue 3 + TypeScript + Prettier）
├── .prettierrc.json            # Prettier 格式化规范
├── .editorconfig               # 跨编辑器缩进与换行符规范
├── .githooks/pre-commit        # 本地提交前检查脚本
├── .github/workflows/
│   ├── ci.yml                  # PR / main 分支自动化质量门禁
│   └── release.yml             # v* Tag 触发多平台桌面端安装包 + CLI 二进制发布
├── docs/
│   ├── ROADMAP.md              # 三阶段实施路线图
│   └── ENGINEERING.md          # 本工程规范文档
├── crates/
│   ├── core/                   # 纯 Rust 流式引擎（唯一业务逻辑层，禁止依赖 Tauri / UI）
│   └── cli/                    # 薄 CLI 适配层（仅参数解析、调用 core、格式化输出与退出码）
├── src-tauri/                  # Tauri 2 原生壳（仅做 IPC 绑定、对话框/事件桥接）
└── src/                        # Vue 3 + TypeScript + Tailwind CSS v4 + shadcn-vue 桌面端
    ├── components/             # UI 组件（shadcn-vue 位于 components/ui/）
    ├── composables/            # 响应式状态与业务组合式函数
    ├── lib/                    # 纯工具函数（utils.ts）与 Tauri IPC 封装（ipc.ts）
    └── types/                  # 与 Rust serde 对齐的 TypeScript 类型定义
```

### 架构边界约定

- **核心下沉**：所有文件 IO、流式扫描、摘要计算、分片与转码逻辑必须位于 `crates/core`，且提供单元测试。
- **薄适配层**：`crates/cli` 与 `src-tauri` 不得编写核心校验算法；`src-tauri` 对外命令命名统一使用 `cmd_*` 前缀。
- **前端解耦**：Vue 组件禁止直接散落调用 `@tauri-apps/api/core` 的 `invoke(...)`，统一经由 `src/lib/ipc.ts` 调用，类型统一维护在 `src/types/toolkit.ts`。平台相关命令封装可拆分在 IPC 边界层 `src/lib/ipcPlatform.ts`，文件处理相关命令封装可拆分在 `src/lib/ipcFileOps.ts`，并由 `src/lib/ipc.ts` 统一重导出，组件不得直接导入这些内部模块。
- **前后端序列化对齐**：Rust DTO 统一标注 `#[serde(rename_all = "camelCase")]`，与 TypeScript 字段一一对应。

---

## 2. 编码与提交规范

### Rust 规范

- 统一通过 `cargo fmt` 格式化（4 空格缩进、最大行宽 100、LF 换行）。
- 必须通过 `cargo clippy --all-targets -- -D warnings`，零警告合入。
- `crates/core` 禁止在生产代码中对外部输入使用 `.unwrap()` / `.expect()`，错误统一通过 `thiserror` 向上传播。
- 所有文件处理函数必须采用流式缓冲读写（`BufReader` / `BufWriter`），禁止将整文件读入内存。

### 前端（Vue 3 + TypeScript）规范

- 严格 TypeScript（`strict: true`），禁止隐式 `any`。
- 统一使用 `Prettier`（单引号、无分号、100 列宽）与 `ESLint`（Flat Config），提交前零错误、零警告。
- 样式统一基于 Tailwind CSS v4 + CSS 变量主题令牌与 `shadcn-vue` 组件体系，不使用内联硬编码色值。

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
# 前端：格式化 + ESLint + Vue/React 类型检查 + Vitest 单测 + 双入口 Vite 构建
npm run check:fe

# 迁移期 React 独立预览（浏览器访问 react.html，产物输出至 dist-react，不影响默认 Vue 入口）
npm run dev:react
npm run build:react

# Rust Core & CLI：fmt + clippy (-D warnings) + cargo test
npm run check:rs

# Tauri 原生壳：fmt + clippy (-D warnings)
npm run check:tauri
```

自动修复格式化与可自动修复的 Lint 问题：

```bash
npm run format && npm run lint:fix && cargo fmt --all && cargo fmt --manifest-path src-tauri/Cargo.toml
```

---

## 4. CI/CD 集成体系

1. **PR / Push 质量门禁（`.github/workflows/ci.yml`）**
   - `frontend`：在 Ubuntu 上执行 `npm ci` 与 `npm run check:fe`。
   - `rust-core-cli`：在 Ubuntu 上执行 `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。
   - `tauri-check`：在 Ubuntu（安装 WebKit 系统依赖）与 macOS 上验证 `src-tauri` 的 `fmt` 与 `clippy`。
2. **版本发布流水线（`.github/workflows/release.yml`）**
   - 推送 `v*` Tag 时自动触发。
   - `build-tauri`：构建 macOS (aarch64 / x86_64)、Ubuntu、Windows 安装包并上传至 GitHub Release 草稿。
   - `build-cli`：并行构建 macOS (aarch64 / x86_64)、Linux (x86_64)、Windows (x86_64) 的 `ottok` 独立压缩包及 `.sha256` 校验文件并附带上传至同一 Release。
