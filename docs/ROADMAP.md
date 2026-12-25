# OttoK（`batch-toolkit`）业务蓝图与三阶段实施路线图

> **一句话定位**：**OttoK**（桌面端 `OttoK` + 命令行 `ottok`）是 **OtterFlow** 批处理体系（`batch-platform` + `batch-console`）的**离线大文件前哨工具箱**——纯本地、零后端、数据不出本机，覆盖批处理大文件“造数联调 → 入站自检 → 交接验签 → 排障修数 → 离线对账 → 合规脱敏”全离线生命周期。

## 六大核心业务模块

| #     | 业务模块                                 | 解决的真实痛点                                                                    | 核心能力                                                                                                                                                                                           |
| ----- | ---------------------------------------- | --------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1** | **流式预检与汇总核对（Inspect）**        | 大文件直接进 `batch-platform` 跑半小时才因脏数据失败                              | CSV（RFC 4180 引号感知）/ 分隔符 / 定长流式扫描；坏行定位到行号与列/字节偏移；UTF-8/GB18030、BOM、LF/CRLF 混排检测；Header/Trailer 尾行总笔数与金额精确十进制累加核对                              |
| **2** | **`.chk` 交接验签（Sidecar）**           | `batch-platform` 入站到达组强依赖 `file-sidecar-manifest-v1` `.chk`，人工核验易错 | 严格对齐 `batch-platform` 协议一键生成/核验 `.chk`（`SHA-256`、`sizeBytes`、`recordCount`、`bizDate`/`batchNo`/`fileGroupCode`、防路径穿越）；支持整目录批量到达组验签与 `.gz`/`.zip` 原始字节摘要 |
| **3** | **大文件浏览与检索（Explore & Search）** | 10GB 文件 Excel/VS Code 打不开，运维查单笔记录或尾行汇总极其痛苦                  | 恒定低内存秒开；头/尾（Head/Tail）直达、稀疏索引按行号跳转、点击异常行直跳上下文、文本/表格双视图；按关键词 / 正则 / 指定列流式检索并导出命中行                                                    |
| **4** | **清洗、转码与分合（Transform）**        | 发现脏数据或编码不对后，仍需手写临时脚本修数才能重跑                              | 一键坏行剥离（输出 `*.clean` + `*.bad`）；GB18030 ↔ UTF-8（去 BOM）、CRLF ↔ LF 流式转码；按行数/体积流式分片（保留表头 + 自动生成每片 `.chk`）与合并；`.gz` 流式压/解压与双摘要核对                |
| **5** | **双文件离线对账（Reconcile / Diff）**   | 导出重跑前后对比、上下游文件核对往往要导入数据库才能比                            | 双大文件流式按主键列或整行哈希比对，统计左多 / 右多 / 字段差异笔数与明细并导出差异报告                                                                                                             |
| **6** | **离线脱敏 & 仿真造数（Mask & Mock）**   | ① 生产坏文件需脱敏才能发研发排查；② 联调/压测缺百万行带异常样本的大文件           | 离线按列脱敏手机号、身份证、银行卡、姓名等敏感字段；秒级流式生成指定行数/体积的 CSV/定长测试文件，支持按比例注入坏行并附带合规 `.chk`                                                              |

## 架构铁律（跨阶段不可违背）

1. **零后端耦合**：纯本地运行，不依赖 `batch-platform` / `batch-console` 运行时或数据库；业务交接契约通过标准化本地文件（如 `file-sidecar-manifest-v1` `.chk` / JSON Schema）交互。
2. **恒定低内存（O(单行)）**：所有核心扫描、校验、检索、分片、转码逻辑必须严格流式实现，处理 10GB+ 文件时常驻内存稳定在数 MB 级别。
3. **单一核心源（Single Core）**：业务逻辑只写在 `crates/core`，`crates/cli`（`ottok`）与 `src-tauri` 仅作薄适配层，保证桌面端与命令行行为 100% 一致。
4. **可验证交付**：每个阶段交付均需通过 `npm run check`（前端格式化/Lint/类型/单测/构建 + Rust fmt/clippy/test + Tauri clippy）与自动化 CI 门禁。

---

## Phase 0：主链路闭环（模块 1 + 2 + 3 基础版 & 工程体系）

**目标**：建立完整工程规范与 CI/CD，打通“流式预检 → `batch-platform` `.chk` 交接验签 → 异常行直跳预览”主链路，确保 10GB+ 大文件不卡顿、可取消、定位准。

### 0.1 骨架、工程规范、品牌与集成体系

- [x] 统一代码规范：`.editorconfig`、`rustfmt.toml`、`clippy.toml`、`eslint.config.js`、`.prettierrc.json`
- [x] 前端测试框架与类型边界：接入 `vitest` + `happy-dom`，抽离 `src/types/toolkit.ts` 与 `src/lib/ipc.ts`
- [x] 本地统一校验入口：`npm run check` 及 `.githooks/pre-commit`
- [x] 完整 CI/CD 流水线：`.github/workflows/ci.yml` + 升级 `.github/workflows/release.yml`（`OttoK` 安装包 + 多平台 `ottok` CLI + `.sha256`）
- [x] OtterFlow 家族小水獭图标（亮/暗双版）+ 桌面端三态暗黑模式（`useTheme`）+ 品牌定名 **OttoK** / `ottok`

### 0.2 异步流式引擎与进度/取消机制

- [x] `crates/core` 引入 `ProgressEvent` 回调与 `CancelToken`（`Arc<AtomicBool>`），按字节步长上报已扫字节、总字节、已扫行数、吞吐速率（MB/s）。
- [x] `src-tauri` 命令升级为 `async fn` + `tauri::async_runtime::spawn_blocking`，通过 Tauri Channel 向前端实时推送进度，新增 `cmd_cancel_task`。

### 0.3 预检引擎精度增强、智能嗅探 & `.chk` 对齐 `batch-platform`

- [x] **智能文件嗅探（Auto-Sniff，借鉴 `DevToys` / `qsv`）**：读前 64 KiB 瞬间探测分隔符、定长特征、BOM、换行风格与同目录配对 `.chk`。
- [x] **稀疏行偏移索引（Sparse Line Index，借鉴 `klogg`）**：全量巡检时每 4,096 行顺带记录字节偏移，支撑大文件任意异常行近 O(1) 毫秒级 `seek` 跳转。
- [x] 支持 **CSV 引号感知模式**（RFC 4180 开关 vs 简单分隔符切分），避免含分隔符字段误报列数异常。
- [x] 增加文件级健康指标：UTF-8 BOM 检测、换行符风格统计（`LF` / `CRLF` / `MIXED` / `NONE`）、空行统计、自定义跳过表头/表尾行数、耗时与吞吐统计。
- [x] 将 `crates/core/src/sidecar.rs` 对齐 `batch-platform` 的 `file-sidecar-manifest-v1`（入站）与 `dispatch-sidecar-manifest-v1`（出站）JSON 契约：
  - 必填字段：`schemaVersion`、`fileName`（禁止 `..`、`/`、`\` 路径穿越）、`sizeBytes`、`checksumType`（强制 `SHA-256` / `SHA256`，拒绝 MD5）、`checksumValue`、`checksumScope`（默认 `RAW_OBJECT`）；
  - 可选业务字段：`bizDate`（ISO `yyyy-MM-dd`）、`batchNo`、`recordCount`、`tenantId`、`fileGroupCode`、`generatedAt`；
  - 向下兼容读取早期 MVP `.chk` 格式。

### 0.4 预览与错误定位闭环

- [x] 异常列表支持点击行号直接定位至上下文预览并高亮异常行。
- [x] 预览面板支持**原始文本 / 分隔符表格**双视图切换、翻页与行号跳转。
- [x] 支持导出预检报告（JSON / Markdown）。

### 0.5 OttoK 桌面端工作台 UI

- [x] 搭建左侧精简导航栏（覆盖全部六大业务模块），采用 Apple HIG + Tailwind v4 语义令牌设计。
- [x] 支持系统拖拽文件放入、实时进度条与一键取消、人性化文件大小（KB/MB/GB）与扫描速率（MB/s）、SHA-256 一键复制。

---

## Phase 1：高频批处理生产力扩展（模块 1/2/3/4/6 增强）

**目标**：覆盖研发与运维在离线修数、编码清洗、大文件检索与联调造数中的高频刚需。

- [x] **目录级 `.chk` 批量验签**：一次核验整个目录下所有数据文件与伴随 `.chk`（模拟到达组 `ALL_OF` 完整度检查）。
- [x] **大文件流式检索（Search）**：按关键词或指定列流式搜索匹配行，支持点击直跳上下文与导出命中结果。
- [x] **一键坏行剥离、规范化与流式分合（Transform）**：输出 `*.clean` + `*.bad`；去 BOM 与 LF/CRLF 规范化；按行数/字节流式分片（保留表头 + 自动生成分片 `.chk`）与多文件合并。
- [x] **仿真大文件造数（Mock Generator）**：秒级流式生成 CSV/定长测试文件，支持按比例注入坏行并附带合规 `.chk`。
- [x] **CLI 生产力增强**：`ottok` 补齐 `sniff` / `validate-rules` / `chk-verify-dir` / `search` / `clean` / `normalize` / `split` / `merge` / `reconcile` / `mask` / `mock` 子命令与端到端集成测试。
- [ ] **可选增强（依赖外网 crate）**：集成 `encoding_rs`（GB18030 流式转码）与 `flate2`（`.gz` 流式压/解压）。

---

## Phase 2：高阶对账、合规脱敏与极致性能（模块 1/3/5/6 高阶版）

**目标**：提供企业级离线对账、合规脱敏与超大规模文件的毫秒级交互体验。

- [x] **Header/Trailer 汇总核对与轻量 Schema 规则**：核对明细笔数与金额精确十进制累加和（`i128` 10^6 缩放零浮点误差）；支持列必填、长度、数值、ISO 日期与枚举规则校验。
- [x] **双文件离线对账（Reconcile / Diff）**：流式按主键列或整行哈希比对两大文件，输出左多 / 右多 / 字段差异明细与导出。
- [x] **敏感数据离线脱敏（Mask）**：按列规则本地脱敏手机号、身份证、银行卡、姓名、邮箱与 SHA-256 哈希。
- [x] **Tail 末尾预览**：支持从 EOF 反向分块读取末尾 N 行（Tail）秒级核验汇总尾标。

---

## Phase 3：五大离线生态与高阶排障扩展

**目标**：在不破坏「纯离线、零后端、单核心」铁律的前提下，全面补齐金融/政企批处理大文件的编码生态、离线 Schema 契约联动、自动化流水线、列级数据画像与桌面端合规体验。

1. **格式与编码生态扩展**：`GBK` / `GB18030` / `UTF-16` / `Windows-1252` 自动探测与流式转码；`.gz` 压缩包零落盘直检与流式压/解压；`JSONL / NDJSON` 流式结构预检。
2. **与 `batch-platform` 离线契约联动**：`.ottok-schema.json` 规则模板导入/导出；Header/Trailer 尾标记录自动提取比对；`dispatch-sidecar-manifest-v1` 出站回盘 `.chk` 生成与验签。
3. **批量流水线与目录巡检**：`.ottok-recipe.json` 多步离线流水线（转码 → 规范化 → 剥离 → 脱敏 → 分片 → `.chk`）与 `ottok run-recipe`；整目录批量预检并输出 Markdown 体检总报告。
4. **数据剖析、定长标尺与高阶对账**：单趟流式列级数据画像（空值率、字节长、数值 Min/Max/Sum、Top-K 枚举）；定长文件可视化字节标尺（Ruler）；复合主键、忽略列与金额容差对账。
5. **桌面端体验与安全合规增强**：本地最近文件快速切换、脱敏合规审计摘要报告导出（前后 SHA-256 + 策略 + 命中数）。
