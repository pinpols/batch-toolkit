# OttoK 开发验证试点派工单

2026-12-30 · 4/4，已完成（方法对照与回归测试已固化；原生 Tauri GUI 窗口与非 macOS 平台按实保留未验证缺口）。工作区 `3a154c7`（分支 `feat/mcp-setup-and-doctor`），本地 `origin/main` 快照 `f9ebff8`。本页独立排期，无需等待平台或控制台。

优先试用 [pstack 固定版本](https://github.com/cursor/plugins/tree/af458a9b16b38f5777f6961c27cd628910380dfa/pstack) 的 `create-verification-skill` 与 `benchmark-checklist`。试验限开发客户端（本次为 Antigravity 环境下按固定版本方法手工对照，未安装/修改任何全局插件）。保留[工程门禁](ENGINEERING.md)、[Rust 规范](RUST_STANDARDS.md)和[本地 MCP 边界](AI_INTEGRATION.md)。产品保持 100% 离线，不引入模型依赖、网络通道或密钥。全部使用临时目录合成文件，不使用客户数据。

## 工作顺序

- [x] **OT-01 · 建立原流程基线。** 负责人：Antigravity · 复核：独立重放 · 2026-12-30。已记录仓库 SHA、未提交文件、操作系统、工具链版本、合成文件生成方式/行数/字节数/SHA-256，并完成 4 条基线命令实测。
- [x] **OT-02 · 同一文件跨入口核验。** 负责人：Antigravity · 复核：独立重放 · 2026-12-30。已用 CLI（`ottok chk-verify`）、本地 stdio MCP（`ottok mcp --allow-dir` → `ottok_chk_verify`）与桌面端 React 面板层（`SidecarPanel` + `src-tauri::cmd_verify_chk` 契约）核验同一对合法与单字节篡改样本，并补充等长单字节篡改前端契约回归测试。
- [x] **OT-03 · 长任务与过期结果。** 负责人：Antigravity · 复核：独立重放 · 2026-12-30。已核查 `useScopedVersion` 与 `CancelToken` 全链路调用路径，验证扫描中取消、切文件 A→B、同路径重开（`fileVersion` 递增）、重复执行与正常完成对照，并补齐 4 处真实覆盖缺口的 Rust/React 回归测试。
- [x] **OT-04 · 复核和取舍。** 负责人：Antigravity · 复核：独立干净临时目录重放 · 2026-12-30。已从全新临时目录独立重放 OT-02/OT-03 并清理全部临时样本，仅固化确有增益的自动化回归测试与验证记录，决定 `batch-toolkit` 保持 0 个项目 Skill（沿用 `AGENTS.md` + `docs/ENGINEERING.md` + `npm run check`），最终 `npm run check` 全绿通过。

## 可复用入口

在仓库根目录逐项运行，记录各自退出状态。

```sh
cargo test -p batch-toolkit-core --test sidecar_contract
cargo test -p batch-toolkit-cli --test cli_e2e --test mcp_e2e
npm run test:fe -- src/features/sidecar/SidecarPanel.react.test.tsx
npm run check
```

CLI 复用 `ottok chk-gen` 与 `ottok chk-verify`，MCP 复用 `ottok_chk_verify` 及 `--allow-dir` 路径围栏。仅在临时目录生成清单。检查 `useScopedVersion` 和 `CancelToken` 的实际调用路径。原生桌面未启动时，前端测试通过也要保留桌面验收缺口。回退时关闭隔离试验配置，只清理本轮临时样本。

## 认领与交付

认领时在任务行补负责人、复核人和日期。先记录分支、HEAD、工作区差异及所用客户端，在独立工作区保留原流程基线。用同一输入、模型和预算比较原流程与候选方法。记录实际加载的方法与缺失能力，未能运行的项目保持开放。

交付记录按任务追加「SHA / 环境 / 命令及退出码 / 预期与实测 / 脱敏证据路径 / 耗时 / 未验证项 / 复核结论」。复核人用同一输入重放。只有新增可重复的缺陷检出或减少验证成本，且正常对照、业务约束和授权边界无回退，才建议保留。否则撤回本批试验改动，保存对照记录。

本单不授权修改全局客户端配置、上传项目数据、发布、推送或合并。插件不可用时可按固定版本的方法手工对照，单列为方法验证。

---

## 交付证据记录（2026-12-30）

### OT-01 · 原流程基线（方法验证：手工对照）

- **SHA 与工作区**：
  - Branch：`feat/mcp-setup-and-doctor`
  - `HEAD`：`3a154c7164de863731692b2642d3e5da0dc2a663`
  - `origin/main`：`f9ebff88926559627d407906e03e1ff38799d903`
  - 既有未提交改动（完整保留）：`M docs/ENGINEERING.md`、`?? docs/PSTACK_PILOT.md`、`?? docs/TOOLCHAIN_UPGRADE.md`
- **环境与客户端**：
  - OS：`macOS 15.7.3 (24G419)` / `Darwin 24.6.0 arm64`
  - Toolchain：`Node v24.21.0`、`npm 11.19.0`、`rustc 1.96.0 (ac68faa20 2026-05-25)`、`cargo 1.96.0 (30a34c682 2026-05-25)`
  - 客户端：`Antigravity`（未安装 Cursor 插件；按 `cursor/plugins@af458a9b16b38f5777f6961c27cd628910380dfa/pstack` 的 `create-verification-skill` 与 `benchmark-checklist` 原则进行手工方法对照，未修改全局配置）
- **合成样本规格（仅在 `/tmp/ottok-pstack-pilot-*` 生成并在 OT-04 清理）**：
  - 生成方式：确定性 Python 脚本生成 UTF-8 / LF 的 CSV（表头 `order_id,biz_date,account_code,amount_cents,status` + 50 行纯合成订单记录），调用 `ottok chk-gen <valid>/pilot_orders.csv --biz-date 2026-12-30 --batch-no PILOT-001` 生成 `file-sidecar-manifest-v1` `.chk`。
  - 合法样本（`valid/pilot_orders.csv`）：`51` 行、`2644` 字节、`SHA-256 = dd58eda442395ffd38664584e90c16c4b5ef8ab19a29d8fcde7f99ac1ec957db`。
  - 篡改样本（`tampered/pilot_orders.csv` + 原 `.chk` 副本）：同目录同名 `pilot_orders.csv`，仅将字节偏移 `1330`（第 25 条记录金额 `31250`→`91250`）改动 `1` 字节；保持文件名、总字节数（`2644`）与行数（`51`）完全不变，`SHA-256 = ace9c1ea2f965c249575e9fa9acc0e1ceac602cfc5f52f573194ce20708f1c70`。
- **基线命令、退出码与耗时**：

| 命令                                                                  | 退出码 | 耗时   | 实测结果                                                               |
| --------------------------------------------------------------------- | ------ | ------ | ---------------------------------------------------------------------- |
| `cargo test -p batch-toolkit-core --test sidecar_contract`            | `0`    | 0.05s  | `2 passed`（inbound/outbound manifest v1 契约与路径穿越拦截）          |
| `cargo test -p batch-toolkit-cli --test cli_e2e --test mcp_e2e`       | `0`    | 2.61s  | `cli_e2e: 2 passed`、`mcp_e2e: 15 passed`                              |
| `npm run test:fe -- src/features/sidecar/SidecarPanel.react.test.tsx` | `0`    | 1.62s  | `1 file / 5 passed`（基线态）                                          |
| `npm run check`                                                       | `0`    | 49.49s | `check:fe` + `check:rs` + `check:tauri`（含 `src-tauri` 17 tests）全绿 |

- **预期与实测**：4 条基线门禁均预期通过，实测全绿（无阻塞缺陷）。
- **未验证项**：未在 Linux / Windows 跑基线；未启动真实 Tauri GUI 窗口。
- **复核结论**：基线可重复、证据完整，进入 OT-02 / OT-03。

### OT-02 · 同一合成文件跨入口核验

- **核验对象与命令**：
  - CLI：`./target/debug/ottok chk-verify <tmp>/valid/pilot_orders.csv`（退出码 `0`，耗时 `0.006s`）、`./target/debug/ottok chk-verify <tmp>/tampered/pilot_orders.csv`（退出码 `1`，耗时 `0.006s`）。
  - 本地 stdio MCP：`./target/debug/ottok mcp --allow-dir <tmp>`，依次发送 `initialize`、`notifications/initialized` 与 3 次 `tools/call`（`ottok_chk_verify` 合法样本 / 篡改样本 / 围栏外路径 `<tmp>-outside.csv`），EOF 优雅退出（退出码 `0`，总耗时 `0.046s`）。
  - 桌面端 React 组件层 + Tauri 桥接核查：核对 `src-tauri/src/core_commands.rs::cmd_verify_chk` 直接透传 `batch_toolkit_core::verify_chk_file_with_progress` 的 `ChkVerifyResult`（camelCase serde），并在 `src/features/sidecar/SidecarPanel.react.test.tsx` 新增等长单字节篡改回归用例（与核心同构 SHA-256 载荷）。
- **三端跨入口差异对照表**：

| 维度                 | CLI（`ottok chk-verify`）                                                                                            | 本地 stdio MCP（`ottok_chk_verify`）                                                                   | 桌面端（`SidecarPanel` React 组件层 + `cmd_verify_chk` 契约）                                                                  |
| -------------------- | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------ |
| 合法样本结论         | `valid: true`，退出码 `0`，`mismatches: []`                                                                          | `isError: false`，`data.valid: true`，`data.mismatches: []`                                            | 渲染「校验通过」，`onNotify('info', ...)`，`onTaskEnd(status: 'success')`                                                      |
| 篡改样本结论         | `valid: false`，退出码 `1`，精确报告 `checksumValue(SHA-256)` 不一致                                                 | `isError: false`，`data.valid: false`，`data.mismatches` 含同一 SHA-256 差异                           | 渲染「校验不通过」，实测 SHA-256 标红（`text-[var(--destructive)]`），`onNotify('error', ...)` 与 `onTaskEnd(status: 'error')` |
| 协议字段对齐         | `schemaVersion`/`fileName`/`sizeBytes`/`checksumType`/`checksumScope`/`recordCount`/`bizDate`/`batchNo` 全部完整一致 | `data.expected` 与 `data.actual` 与 CLI 字段值 100% 一致                                               | `ChkVerifyResult` 直接承接 Rust serde `camelCase` 字段，与 CLI/MCP 同源                                                        |
| `chkPath` 与外层包装 | 直接输出完整绝对路径与裸 `ChkVerifyResult` JSON                                                                      | `data.chkPath` 脱敏为 basename（`pilot_orders.csv.chk`），外层含 `tool`/`dataLevel: "MASKED"`/`budget` | 显示 `verifyResult.chkPath` 并通过 IPC 进度通道回报任务状态                                                                    |
| 越界路径防护         | CLI 由调用方本地权限控制                                                                                             | 围栏外路径返回 `isError: true` + `errorCode: "PATH_DENIED"`                                            | 通过系统文件选择框 / 拖放路径进入                                                                                              |

- **脱敏证据路径**：临时样本目录已于 OT-04 清理；固化回归用例见 `src/features/sidecar/SidecarPanel.react.test.tsx`。
- **未验证项**：未启动原生 Tauri 桌面 GUI 窗口做真实文件拖入/弹窗交互验收（仅完成 React 组件层 + Tauri `cmd_verify_chk` 源码契约核对）。
- **复核结论**：三端对合法样本与等长单字节篡改样本的核心结论和协议字段完全一致，MCP 的 `chkPath` basename 脱敏与 `PATH_DENIED` 路径围栏符合 `docs/AI_INTEGRATION.md` 设计边界。

### OT-03 · 长任务取消与过期结果隔离

- **调用路径核查**：
  - `CancelToken`：`crates/core/src/progress.rs`（`Arc<AtomicBool>`）→ `crates/core/src/inspect.rs::inspect_file_with_progress`（每 256 行、`read_line_bounded` 内及 EOF 前检查，取消返回 `InspectError::Cancelled` 且不发 `done: true`）→ `src-tauri/src/task_guard.rs::TaskRegistry`（`run_guarded` 注册令牌、排队期每 80ms 轮询取消、`cmd_cancel_task` 置位取消）→ `crates/cli/src/mcp/mod.rs`（请求级 `CancelToken`）→ `src/hooks/useTaskLifecycle.ts` + `src/lib/ipc.ts::cancelTask`。
  - `useScopedVersion`：`src/app/App.tsx::setCurrentFile` 每次载入文件单调递增 `fileVersion` → `src/hooks/useScopedVersion.ts`（`buildFileScopeKey(filePath, fileVersion)`）→ `InspectPanel` / `SidecarPanel` 等全部文件级面板双守卫（`scopeVersion` + 操作序号 `inspectSeqRef` / `activeReportSeqRef`）→ 同时拦截过期扫描回写与导出对话框（`pickSavePath`）挂起期间切文件/重开后的旧报告落盘。
- **场景验证与补齐的真实缺口**：

| 场景                              | 既有覆盖                                                                                   | 本次发现的覆盖缺口与补齐的自动化回归测试                                                                                                                                                                             | 验证结果 |
| --------------------------------- | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| (a) 扫描 A 中途取消               | `inspect.rs` 仅测预置取消；`task_guard.rs` 测排队取消；`App.react.test.tsx` 测模拟任务取消 | `crates/core/src/inspect.rs` 新增 ~9 MiB 流式扫描在首个 `on_progress` 触发取消（`!done`、`bytes_processed < total_bytes`）；`InspectPanel.react.test.tsx` 新增进度上报后取消（`status: 'cancelled'`、无报告/无导出） | 通过     |
| (b) 扫描 A 切到 B                 | `InspectPanel.react.test.tsx` 已有延迟响应丢弃与 `A -> B -> A`                             | 补齐「切到 B 后 B 正常导出到 B 路径，且 A 的滞后响应不覆盖 B」组合回归                                                                                                                                               | 通过     |
| (c) 同路径重开 `fileVersion` 递增 | 仅 `useScopedVersion.react.test.tsx` 独立探针测试                                          | `InspectPanel.react.test.tsx` 新增 `fileVersion: 1 -> 2` 立刻清空旧报告、拦截滞后响应并中止挂起中的旧 MD 导出（`writeTextFile` 不被调用）                                                                            | 通过     |
| (d) 重复执行                      | `taskQueue.react.test.ts` 测同槽位拒绝覆盖                                                 | `InspectPanel.react.test.tsx` 新增 `busy=true` 禁用防重入 + 快速二次触发时第 1 次迟到响应不覆盖第 2 次结果                                                                                                           | 通过     |
| (e) 正常完成对照                  | `InspectPanel.react.test.tsx` 首条小文件预检与导出 MD                                      | `crates/core/src/inspect.rs` 同文件未取消对照（完整行/字节 + `done: true`），确认正常路径零回退                                                                                                                      | 通过     |

- **定向命令与结果**：
  - `cargo test -p batch-toolkit-core cancels_streaming_inspect`：退出码 `0`（`2 passed`，含新增 ~9 MiB 流式中断+对照用例，耗时 `0.63s`）
  - `cargo test --manifest-path src-tauri/Cargo.toml task_guard`：退出码 `0`（`2 passed`，耗时 `0.09s`）
  - `npm run test:fe -- src/features/sidecar/SidecarPanel.react.test.tsx src/features/inspect/InspectPanel.react.test.tsx src/hooks/useScopedVersion.react.test.tsx src/stores/taskQueue.react.test.ts src/app/App.react.test.tsx`：退出码 `0`（`5 files / 29 passed`，耗时 `6.95s`）
- **未验证项**：未在真实运行的原生 Tauri 桌面 GUI 进程中手工验证大文件进度条渲染、点击取消按钮与系统原生保存对话框交互。
- **复核结论**：Rust 流式引擎、Tauri 并发/取消守卫、Zustand 任务槽位与 React `useScopedVersion` 双守卫在组件/单元层级全部闭环。

### OT-04 · 独立干净重放与取舍结论

- **独立重放**：在全新临时目录 `/tmp/ottok-pstack-pilot-replay` 重放合成样本生成、`ottok chk-gen`、`ottok chk-verify`（合法 `0` / 篡改 `1`）、`ottok mcp --allow-dir`（合法 `valid=true` / 篡改 `valid=false` + SHA-256 差异 / 越界 `PATH_DENIED`），结论与 OT-02 100% 一致；随后已彻底清理 `/tmp/ottok-pstack-pilot-r1*` 与 `/tmp/ottok-pstack-pilot-replay*`。
- **取舍与固化决策**：
  - **保留（固化）**：保留本轮新增的 5 条高价值自动化回归测试（`crates/core/src/inspect.rs`、`src/features/sidecar/SidecarPanel.react.test.tsx`、`src/features/inspect/InspectPanel.react.test.tsx`）与本交付记录；直接填补了流式扫描中取消、等长单字节 `.chk` 篡改前端契约、`fileVersion` 同路径重开过期导出拦截与重复执行竞态的真实测试空白，且零性能/业务回退。
  - **不采纳（保持 0 项目 Skill）**：`batch-toolkit` 仓库**不新增** `.agents/skills/` 或 `create-verification-skill` 样板目录。原因：OttoK 已通过 `AGENTS.md` + `docs/ENGINEERING.md` + `npm run check` 形成单一权威事实源，且核心验证可由 `cargo test` / `vitest` 确定性执行；额外维护独立验证 Skill 文档会增加与代码漂移的维护成本，无净收益。
  - **性能结论边界**：本轮未执行固定磁盘缓存/峰值 RSS/多轮重复的独立性能基准测试，遵循 `benchmark-checklist` 原则，不输出任何性能提速结论（取消任务的提前中止不计为提速）。
- **最终全量门禁与未测平台**：
  - 最终 `npm run check`：退出码 `0`，耗时 `104.69s`（`check:fe` + `check:rs` + `check:tauri` 全绿通过，含新增 5 条回归测试）。
  - 未测平台与缺口：Linux、Windows 与真实启动的 macOS 原生 Tauri GUI 窗口交互（本轮仅覆盖 macOS `arm64` 下的 CLI / MCP 真实进程、Rust Core/Tauri 单元测试与 React Vitest 组件测试）。
