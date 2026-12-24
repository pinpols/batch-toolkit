# <img src="assets/app-icon.png" alt="OttoK" width="32" height="32" align="absmiddle" /> OttoK (`batch-toolkit`)

**OttoK**（仓库 `batch-toolkit`，CLI 命令 `ottok`）是纯离线、零后端依赖的批处理大文件桌面与 CLI 工具箱（**Rust + Tauri 2 + Vue 3 + Vite + TypeScript + Tailwind CSS v4 + shadcn-vue**），隶属 **OtterFlow** 产品家族（AI / 吉祥物 **Otto**），与 `batch-platform` / `batch-console` 完全解耦，通过独立 GitHub Releases 分发。

- Agent 开发指南与红线：[AGENTS.md](./AGENTS.md)
- 产品需求规格（PRD）：[docs/PRD.md](./docs/PRD.md)
- 业务蓝图与三阶段路线图：[docs/ROADMAP.md](./docs/ROADMAP.md)
- Rust 编码规范：[docs/RUST_STANDARDS.md](./docs/RUST_STANDARDS.md)
- UI 交互与设计语言规范：[docs/UI_DESIGN_STANDARDS.md](./docs/UI_DESIGN_STANDARDS.md)
- 工程规范与集成指南：[docs/ENGINEERING.md](./docs/ENGINEERING.md)

## 目录结构

```text
batch-toolkit/
├── Cargo.toml                 # Rust Workspace（core + cli + src-tauri）
├── crates/
│   ├── core/                  # 纯 Rust 流式引擎：SHA-256、行数、UTF-8 坏行、分隔符/定长校验、.chk 生成与验签、流式预览
│   └── cli/                   # 独立命令行工具 ottok（crate: batch-toolkit-cli）
├── src/                       # 极简 Vue 3 + Vite 桌面端界面
├── src-tauri/                 # Tauri 2 原生壳（调用 batch-toolkit-core）
└── .github/workflows/
    └── release.yml            # tag (v*) 触发多平台安装包 + CLI 发布到 GitHub Releases
```

## 本地开发与构建

### 1. 运行核心库测试与 CLI

```bash
cargo test -p batch-toolkit-core -p batch-toolkit-cli
cargo run -p batch-toolkit-cli -- inspect ./sample.csv --delimiter ,
cargo run -p batch-toolkit-cli -- chk-gen ./sample.csv
cargo run -p batch-toolkit-cli -- chk-verify ./sample.csv
```

### 2. 一键全量工程校验（与 CI 门禁一致）

```bash
npm install
git config core.hooksPath .githooks
npm run check
```

### 3. 启动 Tauri 2 桌面端开发模式

```bash
npm run tauri dev
```

### 4. 打生产安装包

```bash
npm run tauri build
```

## 前端下载入口集成（零耦合）

在 `batch-console` 中配置可选环境变量即可展示下载入口，不与本仓库代码耦合：

```bash
VITE_BATCH_TOOLKIT_DOWNLOAD_URL=https://github.com/pinpols/batch-toolkit/releases/latest
```

## 开源协议

本项目基于 [Apache-2.0](LICENSE) 协议开源，第三方声明见 [NOTICE](NOTICE)。
