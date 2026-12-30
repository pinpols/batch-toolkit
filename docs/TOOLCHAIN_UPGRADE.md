# OttoK 工具链升级与 TypeScript 兼容方案

2026-12-30 · batch-toolkit `5f211b5` · 已按 O1–O5 落地并通过本机验证（跨平台发布与真机验收待远端 CI/真机复核）。沿用[工程规范](ENGINEERING.md)和[离线边界](AI_INTEGRATION.md)。

**优先处理构建机上的 Node 22，再升级 Vite 与类型工具。** 桌面安装包与 CLI 继续独立运行，用户无需安装 Node。OttoK 可以先试点，不依赖平台和控制台同日切换。

## 分批实施

| 批次          | 当前状态与目标                                                                                                                                                                                                                      | 验收与退回点                                                                                                                                  |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| O1 · Node     | CI 和 Release 固定 22，本机 24.21.0。增加精确版本文件，候选 [Node 26 LTS](https://nodejs.org/en/about/previous-releases) 26.15.1。让两条工作流的三个 Node 安装步骤读取同一文件，@types/node 从 22.20.8 切到 26，并核对 npm 和锁文件 | 干净安装、前端检查、Tauri 开发与打包通过。保留旧 Node 22 构建记录，失败时回退工作流与依赖锁，不改用户环境                                     |
| O2 · 构建     | [Vite 6.4 仅获安全修复](https://vite.dev/releases)。核对 7 和 8 的迁移说明，一起评估 Vite 8.4.6 与 @vitejs/plugin-react 6.4.0。保留 React 19.3.1、Tailwind 4.3.5、Vitest 5.1.2 与 Tauri 2.13 系列                                   | 复测 1420 端口、热更新、别名、CSS、异步资源和打包后离线启动。比对同平台构建耗时、最大 JS 块与安装包体积。失败成对退回 Vite 6.4.6 与插件 4.7.0 |
| O3 · 类型检查 | 按下节从 5.9.3 迁移，先清理配置再验证 6 与 7 的分工                                                                                                                                                                                 | 以独立命令验证两个检查器，禁止忽略 peer 冲突。失败可单独撤回 7 的检查                                                                         |
| O4 · Rust     | 本机 1.96.0，CI 采用 stable。先评估 [Rust 1.101.0](https://www.rust-lang.org/)，核对本机和 CI 的 rustc、Cargo、Clippy、rustfmt 一致性。Edition 2021 到 2024 另立一次变更，分别处理根 workspace 与独立 src-tauri                     | 两套 Cargo.lock 分别审阅。先以旧 Edition 验证新工具链，再测试 Edition 迁移。保留原 Rust 工具链、锁文件和已签名产物                            |
| O5 · 独立维护 | 分开评估 checkout/setup-node v4 到 v7，核对 runner、权限与缓存后固定完整 SHA。Lucide 0.487 到 1.x 单独核对图标替换。用 cargo tree 分析 reqwest、rand 的重复来源                                                                     | 检查安装包和 CLI 产物、签名及来源证明。仅在可测收益明确时合并 Rust 依赖版本，避免为去重更换功能或扩大外联                                     |

## O3 如何使用 TypeScript 7

1. 移除根 tsconfig.json 的 baseUrl，保留 paths 中的 `@/*` 到 `./src/*` 和 vite.config.ts 对应别名。核对 Vitest、编辑器跳转和生产打包。[TypeScript 7 已移除 baseUrl](https://www.typescriptlang.org/tsconfig/baseUrl.html)。
2. 根项目使用 TypeScript 6.0.3，`typescript-eslint` 已按评估结果升级至 8.79.0（其 [TypeScript peer 范围](https://typescript-eslint.io/users/dependency-versions/) 上界为 6.1.0，不强装 7）。先保持 lint、typecheck、build 各自的既有检查。
3. 需要立即试用 7 时，在独立目录 tools/ts7 维护私有 package.json 和单独的 package-lock.json，固定 TypeScript 精确版本，专用脚本 typecheck 执行 `tsc --noEmit -p ../../tsconfig.json`。从仓库根运行 `npm ci --prefix tools/ts7` 和 `npm --prefix tools/ts7 run typecheck`。CI 记录两份 tsc 版本与诊断，先作为并行对照。禁止把该目录加入根工作区提升依赖，也不依赖其他仓库的安装路径。
4. 验证同一错误样本在两条线上都被拦截，检查类型差异、耗时和峰值内存。只有业务检查无退化且有收益时才将 7 提升为必需检查。等现有 lint 工具明确支持同一 7.x 版本后，合并回根依赖，删除独立目录及冗余检查。若收益有限，单用 6 即可。

### 2026-12-30 临时验证

macOS arm64、Node 24.21.0、原有 Vite 6.4.6。复制已安装依赖，临时移除 baseUrl，根 TypeScript 换成 6.0.3，保留 typescript-eslint 8.77.0，另从外部调用 7.0.2 的 tsc。两套无输出类型检查、ESLint、生产构建及 42 个文件的 179 项前端测试通过。Vite 提示存在超过 500 kB 的压缩前分块，应记录大小并分析加载路径，不调高阈值掩盖。该实验尚未验证新锁文件的干净安装、Node 26、Tauri 产物或三平台发布。

## 每批交付条件

- [ ] 在基线和候选分别记录提交、平台、工具版本与锁文件摘要。执行 `npm ci`、`npm run check:fe`，涉及 Rust 或 Tauri 时再跑 `npm run check`。用 `cargo tree -d` 和 `cargo tree --manifest-path src-tauri/Cargo.toml -d` 分别检查依赖。
- [ ] 用 `cargo build --release -p batch-toolkit-cli` 和 `npm run tauri build` 生成测试产物。在支持的 macOS、Windows、Linux 平台验证断网冷启动、含中文路径的文件选择、大文件流式处理与取消、CLI 输出及 MCP stdio。默认关闭平台连接，不新增自动外联。
- [ ] 任何数据差异、权限扩大、离线回归或安装失败均阻断该批。恢复本批前的源码与锁文件，重建并验证上一版可启动、配置可读、文件校验结果一致。将旧版与候选产物摘要、失败日志和未测平台记入对应 PR。

## 2026-12-30 本地实施与验证记录

- **O1 · Node 26 与锁文件**：分支基于 `5f211b5a8ec9`；基线锁定 Node `22.24.0`（npm `10.9.9`）、锁文件 SHA-256 `902c1c27fb57845a7caa44c326bdb89331d963d4253841bcabd33a4b9dabc1a1`，`npm ci --ignore-scripts` 安装 234 个包后 `npm run check:fe` 返回 0（42 文件 / 179 项测试通过，48.85s，Vite `6.4.6` 主块 `636.03 kB` / gzip `170.11 kB`）。候选新增 `.node-version` 与 `.nvmrc`（均为 `26.15.1`），两条工作流的三个 Node 步骤统一读取 `.node-version`，`@types/node` 升至 `^26.6.12`；候选锁文件 SHA-256 `12ed10eaeb061f843e3ef037f87d4128ccfb7da89121027ec77b94de1b773289`，Node `26.15.1`（npm `11.21.3`）干净 `npm ci`（macOS 本地通过 `npm_config_nodedir` 跳过 fsevents node-gyp 下载 Node 头文件，CI Linux 不受影响）安装 225 个包，`npm run check:fe` 返回 0（42 文件 / 179 项测试，28.19s，主块 `610.01 kB` / gzip `164.22 kB`）。两份锁文件均通过 `npm ci` 精确安装，无 peer 冲突强装。
- **O2 · Vite 8 与 Tauri**：成对升级 Vite `8.4.6`、`@vitejs/plugin-react` `6.4.0`，保留 React `19.3.1`、Tailwind `4.3.5`、Vitest `5.1.2`、Tauri `2.13` 系列。Dev server 在 1420 端口 `strictPort` 启动（217ms），返回 `@vite/client` 与 `/src/main.tsx`，`/src/style.css` 200；WebSocket HMR 实测收到 `/src/style.css` 的 `update` 消息；构建通过 `@/*` 别名解析与 CSS 产出，并生成 `mockIpc` / `mockPlatform` / `mockM2` / `mockM2Common` / `mockM3` / `mockM4` 异步分块；主块仍超过 500 kB 警告，未调高阈值掩盖。`cargo build --release -p batch-toolkit-cli` 通过（24.97s，`target/release/ottok` 6,102,256 字节，SHA-256 `7be178425ae5638ec4436b2aa09896643e03bda653c8051a560d74c9af900f47`）；`npm run tauri build` 完成 release 编译与 `OttoK.app` 打包（1m51s）后，在无 GUI 会话的 DMG 步骤因 Finder AppleEvent 超时（-1712）失败；随后 `npm run tauri build -- --bundles app` 成功（34.85s，`OttoK.app` 23.01 MiB，adhoc 签名）。离线冷启动未在真机 GUI 会话中执行。
- **O3 · 类型检查**：根 `tsconfig.json` 移除 `baseUrl`，保留 `@/*` → `./src/*` 与 Vite 别名，根 TypeScript 升至 `6.0.3`（`tsc --version` 6.0.3），`typescript-eslint` 按评估结果升级至 `8.79.0`（peer 仍为 TypeScript `<6.1.0`，锁文件已更新），`npm run lint` 通过。`tools/ts7` 以独立私有 `package.json` / `package-lock.json` 固定 TypeScript `7.1.2`（已忽略 `tools/ts7/node_modules`，不加入根工作区），干净 `npm ci --prefix tools/ts7` 安装 2 个包，`./tools/ts7/node_modules/.bin/tsc --noEmit -p ../../tsconfig.json` 通过。同一错误样本（`export const __probe: number = "bad"`）在 TS 6 与 TS 7 均返回 2 并报 `TS2322`；本机空载类型检查 TS 6 为 10.72s / 峰值 RSS 416,186,368 字节，TS 7 为 0.60s / 162,988,032 字节。CI 新增 TypeScript 7 并行对照步骤并记录两份 tsc 版本与诊断。
- **O4 · Rust 1.101.0**：`rust-toolchain.toml` 固定 `1.101.0`（`profile = "minimal"`，组件 `rustfmt, clippy`），CI 与 Release 的 rust 工具链步骤同步 `toolchain: 1.101.0`；本机实测 `rustc 1.101.0 (4fe83d837 2026-12-22)`、`cargo 1.101.0 (6b5fa4792 2026-12-16)`、`clippy 0.1.101`、`rustfmt 1.12.0-stable`。`npm run check:rs` 46.70s 通过（CLI 7 + CLI E2E 2 + MCP E2E 15 + Core 119 + DTO 1 + Sidecar 2 = 146 项测试），`npm run check:tauri` 118.84s 通过（17 项测试）；两套 `Cargo.lock` 未修改，Edition 2021 保持至后续独立迁移（见下节）。`cargo tree -d --locked` 根 workspace 无重复；`cargo tree --manifest-path src-tauri/Cargo.toml -d --locked` 的重复项来自 Tauri/Quinn 上游依赖图（含 `reqwest 0.12.28` 直连与 `tauri 2.13.1` 使用 `0.13.5`、`rand 0.8.8` 直连与 `quinn-proto` 使用 `0.10.5`），未为去重调整功能、外联或锁文件。
- **O5 · GitHub Actions 与依赖评估**：`actions/checkout` 固定为 `v7.0.1`（`3d3c42e5aac5ba805825da76410c181273ba90b1`），`actions/setup-node` 固定为 `v7.2.0`（`8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce`），覆盖 `ci.yml`、`release.yml`、`codeql.yml`；YAML 解析与 `actionlint -shellcheck="shellcheck -S warning"` 全部通过。其余第三方 Action（`tauri-apps/tauri-action`、`actions/attest-build-provenance@v2`、`actions/dependency-review-action@v4`、`codeql-action@v3`）本轮未升级，保持原样。Lucide 已从 `0.487.0` 单独升级至 `1.96.0`（锁文件固定 `1.96.0`），39 处导入的图标名称无需替换，`check:fe` 全部通过；主包由 `610.01 kB` / gzip `164.22 kB` 变为 `615.49 kB` / gzip `166.02 kB`（+5.48 kB / +1.80 kB gzip），未做逐图标视觉截图核对。
- **未测与后续**：未在本机验证 Windows/Linux 产物、macOS DMG 创建（无 GUI 会话下 Finder AppleEvent 超时，`.app` 已通过 `--bundles app` 生成）、Windows 签名、macOS 公证/签名、离线真机安装包冷启动与中文路径文件选择；基线安装包体积未在本轮生成对比；远端 CI 与真实发布工作流尚未触发。

## 2026-12-30 Rust Edition 2024 迁移记录

- 按 O4 约定另立迁移：根 workspace `Cargo.toml`（`crates/core`、`crates/cli`）与独立 `src-tauri/Cargo.toml` 均从 `edition = "2021"` 迁移到 `edition = "2024"`。
- 按 Rust `1.101.0` 的 2024 格式化风格运行 `cargo fmt`（根 workspace 与 `src-tauri` 分别执行），并应用 clippy 对 Edition 2024 let-chain 的 `collapsible_if` 建议；未改变业务行为与数据契约。
- 验证：根 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（146 项）与 `src-tauri` `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（17 项）全部通过；两份 `Cargo.lock` 未修改。
