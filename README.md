# <img src="assets/app-icon.png" alt="OttoK" width="32" height="32" align="absmiddle" /> OttoK (`batch-toolkit`)

**OttoK**（仓库 `batch-toolkit`，CLI 命令 `ottok`）是离线优先、零后端强依赖的批处理大文件桌面与 CLI 工具箱（**Rust + Tauri 2 + React 19 + Vite + TypeScript + Tailwind CSS v4 + Zustand**），隶属 **OtterFlow** 产品家族，与 [`batch-platform`](https://github.com/pinpols/batch-platform) / [`batch-console`](https://github.com/pinpols/batch-console) 完全解耦，通过独立 GitHub Releases 分发。

> **分支说明**：主分支 `main` 已正式切换为 **React 19** 桌面端；经全量加固与复核通过的 **Vue 3** 最终维护版已作为最新冻结分支归档在 `archive/vue-final`（原始冻结标签 `baseline/vue-final`）。

[![CI Gate](https://img.shields.io/github/actions/workflow/status/pinpols/batch-toolkit/ci.yml?branch=main&style=flat-square&logo=githubactions&logoColor=white&label=CI%20Gate)](https://github.com/pinpols/batch-toolkit/actions/workflows/ci.yml)
[![CodeQL](https://img.shields.io/github/actions/workflow/status/pinpols/batch-toolkit/codeql.yml?branch=main&style=flat-square&logo=github&logoColor=white&label=CodeQL)](https://github.com/pinpols/batch-toolkit/actions/workflows/codeql.yml)
[![Release](https://img.shields.io/github/actions/workflow/status/pinpols/batch-toolkit/release.yml?style=flat-square&logo=github&logoColor=white&label=Release)](https://github.com/pinpols/batch-toolkit/actions/workflows/release.yml)
<br />
[![License](https://img.shields.io/badge/license-Apache--2.0-3b82f6?style=flat-square)](LICENSE)
![Stack](https://img.shields.io/badge/Rust-Tauri%202%20%2B%20React%2019-f97316?style=flat-square)
![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-555?style=flat-square)
![Offline](https://img.shields.io/badge/runtime-100%25%20offline-2ea44f?style=flat-square)

[核心能力](#核心能力) · [安装与首次打开](#安装与首次打开指南免语言运行时) · [安全与离线承诺](#安全与离线承诺) · [目录结构](#目录结构) · [本地开发](#本地开发与构建) · [文档导航](#文档导航) · [OtterFlow 平台](https://github.com/pinpols/batch-platform)

---

## 核心能力

OttoK 将批处理运维与研发高频的大文件预检、伴随清单验签、清洗分合、脱敏对账与日志排障收敛进一个**纯 Rust 流式核心 + 桌面端 + 单文件 CLI**，支持 GB 级大文件恒定内存处理。

### 1. 嗅探、巡检与数据画像

| CLI 命令                                           | 能力说明                                                                       |
| -------------------------------------------------- | ------------------------------------------------------------------------------ |
| `ottok sniff`                                      | 毫秒级嗅探文件头部：分隔符、定长结构、UTF-8 BOM、换行符与配对 `.chk`           |
| `ottok inspect` / `inspect-dir`                    | 单文件或目录级流式巡检（字节数、行数、SHA-256、非法 UTF-8、列数/定长异常）     |
| `ottok validate-rules` / `validate-schema`         | 轻量列规则、精确十进制金额/笔数核对，以及 `.ottok-schema.json` 契约校验        |
| `ottok profile` / `jsonl-inspect` / `gzip-inspect` | 单趟列级数据画像（空值率、分布、Top-K）、JSONL 结构校验与 `.gz` 零临时文件直检 |
| `ottok log-analyze`                                | 运维大日志单遍流式诊断：分钟级 ERROR 尖峰与多行异常栈 Top-N 聚合               |

### 2. `.chk` 伴随清单与离线对账

| CLI 命令                              | 能力说明                                                                    |
| ------------------------------------- | --------------------------------------------------------------------------- |
| `ottok chk-gen`                       | 生成对齐 `batch-platform` `file-sidecar-manifest-v1` 协议的 `.chk` 校验清单 |
| `ottok chk-verify` / `chk-verify-dir` | 单文件或目录级批量核验数据文件与伴随 `.chk` 一致性（模拟到达组 `ALL_OF`）   |
| `ottok reconcile`                     | 双文件流式离线对账，支持按主键列或整行哈希比对差异                          |

### 3. 检索、清洗、转码、分合与造数

| CLI 命令                                       | 能力说明                                                                                                                   |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `ottok preview` / `search`                     | 流式预览任意行范围或 `--tail` 末尾行；按关键词或指定列检索并可选导出命中行                                                 |
| `ottok clean` / `normalize` / `align`          | 一键坏行剥离、去 BOM 与统一换行符（LF/CRLF）、分隔符列数对齐修复                                                           |
| `ottok fixed-check` / `fixed-convert`          | 定长文件 UTF-8/GBK 精确字节宽检测对齐，以及定长 ↔ 分隔符流式互转                                                           |
| `ottok detect-encoding` / `transcode` / `gzip` | 字符集探测、GB18030/GBK/UTF-16/Windows-1252 → UTF-8 流式转码与 `.gz` 压缩解压                                              |
| `ottok split` / `split-column` / `merge`       | 按行数/字节数/列值分组拆分（可选保留表头并自动生成 `.chk`）及按序合并                                                      |
| `ottok mask` / `mock` / `run-recipe`           | 按列规则离线脱敏、仿真大文件造数（含坏行注入），以及 `.ottok-recipe.json` 多步流水线编排                                   |
| `ottok mcp`                                    | 纯本地 stdio MCP 分析服务（10 个只读/受控临时空间分析工具，附 `setup` / `uninstall` / `status` / `doctor` 一键配置与自检） |

### 4. MCP 快速接入（Claude Code / Codex / Antigravity / 通用 MCP JSON）

```bash
# 一键写入宿主配置（默认先 dry-run 预览；加 --apply 自动备份 .bak 并安全合并）
ottok mcp setup --host claude-code --allow-dir /path/to/batch-files --apply
ottok mcp setup --host codex --allow-dir /path/to/batch-files --apply
ottok mcp setup --host antigravity --allow-dir /path/to/batch-files --apply

# 生成通用标准 mcpServers JSON（仅预览/复制，适用 Cherry Studio / Cline / Claude Desktop 等客户端）
ottok mcp setup --host generic-json --allow-dir /path/to/batch-files

# 运行本地自检（校验二进制、目录可读性与真实 10/10 stdio 工具握手）
ottok mcp doctor --allow-dir /path/to/batch-files
```

- `ottok mcp` 与底层模型解耦，在 Claude Code、Cherry Studio、Cline 等支持本地 stdio MCP 的客户端中接入 DeepSeek 或其他模型即可直接调用全部 10 个分析工具。
- 也可在 **OttoK 桌面端 →「设置」→「AI 接入 (MCP)」** 中通过纯离线图形向导选择授权目录、脱敏等级与目标宿主（`Claude Code` / `Codex` / `Antigravity` / `通用 MCP (JSON)`），完成配置预览、复制、一键写入、卸载与 Doctor 自检（零联网、不内置 LLM，详见 [docs/AI_INTEGRATION.md](docs/AI_INTEGRATION.md)）。

### 5. 按模板编码打开平台模板

通过 `ottok://template?templateCode=TPL_ALPHA` 打开模板页。客户端从第一页搜索，编码完全匹配时显示「已定位」，没有搜索结果时显示未找到提示。若深链指定的 `server` 与已登录的服务不同，客户端不会向当前连接发送该模板编码。请先切换连接，再打开链接。

## 安全与离线承诺

- **默认 100% 纯离线、零后端强依赖**：`crates/core` 与 `ottok` CLI（含纯本地 stdio 的 `ottok mcp`）严禁引入任何网络或数据库依赖，可在完全断网环境 100% 运行；桌面端 `src-tauri` 默认零自动外联、零遥测，仅保留用户手动触发的更新检查与单一默认关闭开关 `platformEnabled=false`（可选 OtterFlow 平台联动，会话 Cookie 仅驻内存），不内置 LLM 联网通道或 API Key 管理；AI 接入统一通过纯本地 stdio `ottok mcp`（默认 `--data-level masked`，显式 `--data-level raw` 仍强制脱敏凭据与令牌；详见 [docs/AI_INTEGRATION.md](docs/AI_INTEGRATION.md)）。
- **恒定内存流式引擎**：大文件巡检、检索、清洗、转码与对账均采用流式分块读取，避免整文件加载导致内存溢出。
- **原子写入与路径围栏**：写盘操作统一走原子落盘与路径边界校验，降低中途失败导致目标文件损坏或越界覆盖的风险。
- **与平台协议对齐但零耦合**：原生兼容 `batch-platform` 的 `file-sidecar-manifest-v1` `.chk` 清单格式，独立构建与发版。

## 安装与首次打开指南（免语言运行时）

**OttoK** 为纯原生轻量安装（约 5~15 MB），**无需安装 Rust、Node.js、Java 或 Python**，全程离线运行、不装后台服务。

前往 [GitHub Releases](https://github.com/pinpols/batch-toolkit/releases/latest) 下载对应平台安装包：

### macOS 安装

1. 下载 `.dmg` 安装包（M1/M2/M3/M4 选 `aarch64.dmg`，Intel 芯片选 `x64.dmg`），双击后将 **OttoK.app** 拖入 `Applications`。
2. **首次打开提示**：由于开源包未配置 Apple 付费公证证书，首次打开若提示「无法验证开发者 / 已损坏」，在终端复制执行一次即可（之后直接双击打开）：

```bash
xattr -cr /Applications/OttoK.app
```

3. 可选安装命令行 `ottok`（解压后放入 `/usr/local/bin`）：

```bash
tar -xzf ottok-*-apple-darwin.tar.gz && sudo mv ottok /usr/local/bin/ && ottok --help
```

### Windows 安装

1. 下载 `OttoK_*_x64-setup.exe`（简体中文安装向导，支持自定义安装路径；有 D 盘推荐选 `D:\OttoK`，无 D 盘保留默认 C 盘即可）。
2. **命令行一键自动选盘安装**（有 `D:\` 默认装 `D:\OttoK`，无 `D:\` 自动装 `C:\OttoK`）：

```powershell
$dir = if (Test-Path "D:\") { "D:\OttoK" } else { "C:\OttoK" }
Start-Process .\OttoK_*_x64-setup.exe -ArgumentList "/S /D=$dir" -Wait
```

3. **首次打开提示**：若弹出 Windows SmartScreen 蓝色提示，点击「更多信息」→「仍要运行」即可。
4. 可选安装命令行 `ottok.exe`（有 D 盘放 `D:\OttoK\cli`，无 D 盘放 `C:\OttoK\cli` 并加入当前用户 `PATH`）：

```powershell
$cliDir = if (Test-Path "D:\") { "D:\OttoK\cli" } else { "C:\OttoK\cli" }
[Environment]::SetEnvironmentVariable("Path", $env:Path + ";$cliDir", "User")
```

## 目录结构

```text
batch-toolkit/
├── Cargo.toml                 # Rust Workspace（core + cli + src-tauri）
├── crates/
│   ├── core/                  # 纯 Rust 流式引擎：巡检、.chk、检索、清洗、转码、分合、对账、脱敏、造数、日志诊断
│   └── cli/                   # 独立命令行工具 ottok（crate: batch-toolkit-cli）
├── src/                       # React 19 + Vite + TypeScript + Tailwind CSS v4 + Zustand 桌面端界面
│   ├── app/                   # 根壳、工作台编排与 ErrorBoundary
│   ├── features/              # 九大业务模块面板（inspect/sidecar/explore/transform/reconcile/maskMock/recipe/log/rename/platform）
│   ├── components/            # 布局壳（layout/）、弹窗与基础控件（ui/）
│   ├── hooks/                 # 主题、偏好、快捷键、桌面事件与统一文件版本守卫（useScopedVersion）
│   ├── stores/                # Zustand 单实例并发任务队列
│   ├── lib/                   # IPC 统一封装层（ipc*.ts）、纯工具函数与浏览器按需模拟层
│   └── types/                 # 与 Rust serde 对齐的 TypeScript DTO 类型
├── src-tauri/                 # Tauri 2 原生壳（调用 batch-toolkit-core）
└── .github/workflows/
    ├── ci.yml                 # Rust / 前端 / 工程规范持续集成门禁
    └── release.yml            # tag (v*) 触发多平台安装包 + CLI 发布到 GitHub Releases
```

## 本地开发与构建

### 1. 运行核心库测试与 CLI

```bash
cargo test -p batch-toolkit-core -p batch-toolkit-cli
cargo run -p batch-toolkit-cli -- sniff ./sample.csv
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

在 [`batch-console`](https://github.com/pinpols/batch-console) 中配置可选环境变量即可展示下载入口，不与本仓库代码耦合：

```bash
VITE_BATCH_TOOLKIT_DOWNLOAD_URL=https://github.com/pinpols/batch-toolkit/releases/latest
```

## 文档导航

| 文档                                             | 说明                                            |
| ------------------------------------------------ | ----------------------------------------------- |
| [产品需求规格 (PRD)](docs/PRD.md)                | 离线工具箱定位、场景与功能规格                  |
| [业务蓝图与路线图](docs/ROADMAP.md)              | 三阶段演进规划与里程碑                          |
| [Rust 编码规范](docs/RUST_STANDARDS.md)          | 流式处理、错误处理与安全边界规范                |
| [UI 设计与交互规范](docs/UI_DESIGN_STANDARDS.md) | 桌面端视觉语言与交互范式                        |
| [工程规范与集成指南](docs/ENGINEERING.md)        | CI 门禁、构建与零耦合集成规范                   |
| [React 迁移与验收记录](docs/REACT_MIGRATION.md)  | M0–M6 切换记录、真机实测与回退基线              |
| [AI 接入与 MCP 规范](docs/AI_INTEGRATION.md)     | 纯本地 stdio `ottok mcp`（A0–A2）规范与宿主配置 |
| [AGENTS.md](AGENTS.md)                           | 开发约定与工程红线                              |

## 版本演进与许可

参与开发前请参阅 [CONTRIBUTING.md](CONTRIBUTING.md) 与 [AGENTS.md](AGENTS.md)；版本变更记录见 [CHANGELOG.md](CHANGELOG.md)；安全漏洞请通过 [.github/SECURITY.md](.github/SECURITY.md) 私下报告。

本项目基于 [Apache-2.0](LICENSE) 协议开源，第三方声明见 [NOTICE](NOTICE)。
