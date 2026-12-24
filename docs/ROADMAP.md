# Batch Toolkit 三阶段实施路线图（Roadmap）

> 本文档定义 `batch-toolkit`（纯离线、零后端依赖的批处理大文件桌面与 CLI 工具箱）从 MVP 骨架到生产级发布的三阶段演进方案。

## 架构铁律（跨阶段不可违背）

1. **零后端耦合**：纯本地运行，不依赖 `batch-platform` / `batch-console` 运行时或数据库；业务规则与交接契约通过标准化本地文件（如 `file-sidecar-manifest-v1` `.chk` / JSON Schema）交互。
2. **恒定低内存（O(单行)）**：所有核心扫描、校验、分片、转码逻辑必须严格流式实现，处理 10GB+ 文件时常驻内存稳定在数 MB 级别。
3. **单一核心源（Single Core）**：业务逻辑只写在 `crates/core`，`crates/cli` 与 `src-tauri` 仅作薄适配层，保证桌面端与命令行行为 100% 一致。
4. **可验证交付**：每个阶段交付均需通过 `npm run check`（前端格式化/Lint/类型/单测/构建 + Rust fmt/clippy/test + Tauri clippy）与自动化 CI 门禁。

---

## Phase 0：基础闭环与工程可用性（当前优先）

**目标**：建立完整的工程规范与 CI/CD 体系，使桌面端与 CLI 在 10GB+ 真实大文件场景下不卡顿、可取消、定位准确、可直接多平台发布。

### 0.1 骨架、工程规范与集成体系

- [x] 统一代码规范：`.editorconfig`、`rustfmt.toml`、`clippy.toml`、`eslint.config.js`、`.prettierrc.json`
- [x] 前端测试框架与类型边界：接入 `vitest` + `happy-dom`，抽离 `src/types/toolkit.ts` 与 `src/lib/ipc.ts`
- [x] 本地统一校验入口：`npm run check`（覆盖 FE + Rust Workspace + Tauri）及 `.githooks/pre-commit`
- [x] 完整 CI/CD 流水线：`.github/workflows/ci.yml`（PR 门禁）+ 升级 `.github/workflows/release.yml`（桌面端安装包 + 多平台 CLI 二进制 + SHA256SUMS）
- [x] 补齐 `src-tauri/icons/` 应用图标与 `package-lock.json`

### 0.2 异步流式引擎与进度/取消机制

- [ ] `crates/core` 引入 `ProgressCallback` 与 `CancelToken`（`Arc<AtomicBool>`），按字节步长上报已扫字节、总字节、已扫行数、吞吐速率（MB/s）。
- [ ] `src-tauri` 命令升级为 `async fn` + `tauri::async_runtime::spawn_blocking`，通过 Tauri Channel/Event 向前端实时推送进度，新增 `cmd_cancel_task`。

### 0.3 预检引擎精度增强

- [ ] 支持 **CSV 引号感知模式**（RFC 4180 开关 vs 简单分隔符切分），避免含分隔符字段误报列数异常。
- [ ] 增加文件级健康指标：UTF-8 BOM 检测、换行符风格统计（LF / CRLF / 混用告警）、空行统计、自定义跳过表头/表尾行数。
- [ ] 集成 `encoding_rs`，支持 UTF-8 / GB18030 自动探测与手动指定编码巡检。

### 0.4 预览与错误定位闭环

- [ ] 异常列表支持点击行号直接定位至上下文预览并高亮异常行。
- [ ] 预览面板支持**原始文本 / 分隔符表格**双视图切换、翻页与行号跳转。
- [ ] 支持导出预检报告（JSON / Markdown）与异常行样本。

### 0.5 桌面端 UI 升级（shadcn-vue）

- [ ] 搭建左侧精简导航栏（文件预检 / `.chk` 校验 / 流式预览 / 工具箱），落地标准 `shadcn-vue` 组件（Button / Input / Badge / Tabs / Progress / Table / Tooltip）。
- [ ] 支持系统拖拽文件放入、人性化文件大小（KB/MB/GB）与耗时/速率显示、SHA-256 一键复制、明亮/暗黑主题切换。

**Phase 0 验收标准**：

- 对 1GB+ CSV 文件执行预检时界面保持 60fps、进度条平滑更新、点击取消在 200ms 内中止；
- `npm run check` 全绿，GitHub Actions `ci.yml` 与 `release.yml` 均无报错。

---

## Phase 1：高频批处理核心能力扩展

**目标**：覆盖研发与运维在离线数据准备、对账与故障排查中的高频痛点。

### 1.1 `.chk` 伴随校验文件对齐 `batch-platform` 协议

- [ ] 将 `crates/core/src/sidecar.rs` 对齐 `batch-platform` 的 `file-sidecar-manifest-v1`（入站）与 `dispatch-sidecar-manifest-v1`（出站）JSON 契约：
  - 必填字段：`schemaVersion`、`fileName`（禁止 `..`、`/`、`\` 路径穿越）、`sizeBytes`、`checksumType`（强制 `SHA-256` / `SHA256`，拒绝 MD5）、`checksumValue`、`checksumScope`（默认 `RAW_OBJECT`）；
  - 可选业务字段：`bizDate`（ISO `yyyy-MM-dd`）、`batchNo`、`recordCount`、`tenantId`、`fileGroupCode`、`generatedAt`。
- [ ] 支持**目录级批量校验**（一次核验整个目录下所有数据文件与伴随 `.chk`）。

### 1.2 大文件流式分片（Split）与合并（Merge）

- [ ] 按**行数**或**字节上限**流式切分大文件（可选保留表头、自动为每个分片生成 `.chk`）。
- [ ] 支持多文件按序流式合并（可选跳过后续文件表头并生成合并后 `.chk`）。

### 1.3 流式转码与坏行清洗（Convert / Clean）

- [ ] 支持 GB18030 ↔ UTF-8（去 BOM）、CRLF ↔ LF 流式转换。
- [ ] 支持一键**坏行剥离**：将合法行与异常行分别流式写出为 `*.clean` 与 `*.bad`，便于快速修数重跑。

### 1.4 CLI 生产力增强

- [ ] 新增 `--format human|json` 输出模式与 TTY 自适应进度条。
- [ ] 新增 `split` / `merge` / `convert` / `batch-verify` 子命令，并补全 CLI 端到端集成测试。

**Phase 1 验收标准**：

- 所有新增能力在 `crates/core` 有完整单元测试覆盖，CLI 与桌面端共享同一套 Core 实现；
- 5GB 文件分片/转码过程常驻内存 < 32MB。

---

## Phase 2：高级校验与性能极致化

**目标**：提供离线规则预演与超大规模文件的秒级交互体验。

### 2.1 轻量 Schema 规则预检

- [ ] 支持加载本地 JSON/YAML 规则文件（字段必填、正则、数值/日期格式、定长字段切片定义），提前离线拦截脏数据。
- [ ] 规则描述结构保持与 `batch-platform` 概念兼容，但零代码/运行时耦合。

### 2.2 稀疏行偏移索引与 Tail 预览

- [ ] 首次巡检时按固定步长（如每 10,000 行）记录字节偏移索引，实现 10GB 文件任意行号毫秒级跳转。
- [ ] 支持文件末尾 N 行（Tail）快速定位查看（用于核验汇总尾行/对账尾标）。

### 2.3 性能与内存回归基准

- [ ] 增加大文件流式吞吐与峰值内存基准测试（`cargo bench` / CI 性能基线记录）。
- [ ] 探索 SIMD 行分隔符扫描（如 `memchr`）与并行摘要计算优化。
