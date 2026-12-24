# batch-toolkit

纯离线、零后端依赖的批处理大文件桌面与 CLI 工具箱（**Rust + Tauri 2 + Vue 3 + Vite + TypeScript + Tailwind CSS v4 + shadcn-vue**），与 `file-batch-system` / `batch-console` 完全解耦，通过独立 GitHub Releases 分发。

## 目录结构

```text
batch-toolkit/
├── Cargo.toml                 # Rust Workspace（core + cli + src-tauri）
├── crates/
│   ├── core/                  # 纯 Rust 流式引擎：SHA-256、行数、UTF-8 坏行、分隔符/定长校验、.chk 生成与验签、流式预览
│   └── cli/                   # 独立命令行工具 batch-toolkit-cli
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

### 2. 启动 Tauri 2 桌面端开发模式
```bash
npm install
npm run tauri dev
```

### 3. 打生产安装包
```bash
npm run tauri build
```

## 前端下载入口集成（零耦合）

在 `batch-console` 中配置可选环境变量即可展示下载入口，不与本仓库代码耦合：

```bash
VITE_BATCH_TOOLKIT_DOWNLOAD_URL=https://github.com/pinpols/batch-toolkit/releases/latest
```
