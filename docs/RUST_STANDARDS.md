# OttoK Rust 编码规范

本文档定义 `batch-toolkit`（`crates/core`、`crates/cli`、`src-tauri`）在流式性能、内存安全、错误处理、并发取消、序列化契约与测试方面的统一标准。

---

## 1. 模块分层与依赖纪律

| Crate                   | 职责                                                                               | 严禁事项                                                                     |
| ----------------------- | ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `crates/core`           | 唯一业务逻辑层：流式预检、`.chk` 协议、预览、检索、分合、转码、对账、脱敏、造数    | 禁止依赖 `tauri`、`clap` 或任何 UI/终端库；禁止向 `stdout`/`stderr` 打印日志 |
| `crates/cli`（`ottok`） | 参数解析、调用 `core`、输出 JSON/文本、映射标准退出码（`0`/`1`/`2`）               | 禁止实现核心扫描/校验算法                                                    |
| `src-tauri`             | Tauri 2 命令（`cmd_*`）、`spawn_blocking` 异步调度、Channel 进度推送、取消令牌管理 | 禁止实现核心文件算法；禁止同步阻塞主事件循环                                 |

---

## 2. 流式 IO 与恒定低内存规范

1. **禁止整文件读取**：严禁对用户数据文件调用 `std::fs::read` / `std::fs::read_to_string`（仅允许用于极小的控制文件如 `.chk` manifest，且应先检查文件大小上限如 `<= 1 MiB`）。
2. **固定缓冲与复用**：
   - 流式读入统一使用 `BufReader::with_capacity(256 * 1024, file)`（256 KiB）；
   - 流式写出统一使用 `BufWriter::with_capacity(256 * 1024, file)`，结束前显式调用 `writer.flush()?`；
   - 按行循环读取必须复用单个 `Vec<u8>`（每次循环 `buf.clear()` 后 `read_until(b'\n', &mut buf)`），禁止每行分配新 `String` 除非需要保留样例。
3. **异常与结果有界化**：所有返回给前端/CLI 的明细集合（如 `issues`、`matches`、`diffs`）必须强制带 `max_items` 上限（默认 50，硬上限防 OOM），同时独立保留精确的全量计数器（`u64`）。
4. **单次遍历优先**：能在一趟流式遍历中同时完成的指标（字节数、行数、SHA-256、BOM、换行符、空行、编码/列数校验）必须合并在单次读取循环中，禁止为同一文件重复多次全量扫描。

---

## 3. 错误处理与安全规范

1. **零 `unsafe`**：所有 crate 均开启 `[lints.rust] unsafe_code = "forbid"`。
2. **零生产 panic**：生产代码严禁对外部输入、文件 IO、正则、JSON 解析或索引切片使用 `.unwrap()` / `.expect()` / `panic!()` / `todo!()` / `unimplemented!()`（单元测试 `#[cfg(test)]` 中允许使用 `.unwrap()`）。
3. **结构化错误**：
   - `crates/core` 统一使用 `thiserror::Error` 定义领域错误枚举（如 `InspectError`、`SidecarError`），保留上下文路径与底层 `#[source]`；
   - 任务被用户取消时，统一返回专用错误变体（如 `Cancelled`），不得伪装成 IO 错误。
4. **路径与安全边界**：
   - 解析 `.chk` 中 `fileName` 时，必须严格校验：非空、不含 `/`、`\`、`..`、NUL 字节，且必须与当前被校验数据文件的 `file_name()` 一致；
   - 写出新文件（如 `.chk`、分片、清洗文件）优先使用明确的目标路径，不静默覆盖无关目录。

---

## 4. 异步、进度回调与取消契约

1. **Core 层保持同步纯函数 + 回调注入**：
   - `crates/core` 不引入 `tokio` 运行时，保持零重型异步依赖；
   - 耗时函数提供 `*_with_progress` 版本，接收：
     - `cancel: Option<&AtomicBool>`（采用 `Ordering::Relaxed` 检查，每隔 256 行或 1 MiB 检查一次即可，确保取消延迟 `< 200 ms`）；
     - `on_progress: impl FnMut(TaskProgress)`（按字节节流，例如每推进 `>= 4 MiB` 或每 `>= 100 ms` 上报一次，避免 IPC 刷屏）。
2. **Tauri 层异步桥接**：
   - 所有可能耗时的 `#[tauri::command]` 必须声明为 `async fn`，通过 `tauri::async_runtime::spawn_blocking` 在阻塞线程池运行 `core` 函数；
   - 全局维护 `TaskRegistry`（`Mutex<HashMap<String, Arc<AtomicBool>>>`）管理活跃任务取消令牌，并在任务结束（无论成功、失败或取消）时通过 RAII Guard 清理，防止内存泄漏。

---

## 5. 序列化与命名规范

- 所有对外暴露的 DTO（入参 Options 与出参 Report/Result）必须标注 `#[serde(rename_all = "camelCase")]`；
- 枚举序列化统一使用 `#[serde(rename_all = "SCREAMING_SNAKE_CASE")]`（如 `LF`、`CRLF`、`MIXED`、`INVALID_UTF8`），保持与 `batch-platform` / TypeScript 类型一致；
- 函数参数超过 4 个时，统一收敛为 `*Options` 结构体（配合 `clippy.toml` 的 `too-many-arguments-threshold = 7`）；
- 代码注释使用简体中文说明业务意图与边界条件；公共导出函数写简洁 `///` 文档注释。

---

## 6. 测试与门禁规范

1. **核心模块必有单测**：每个 `crates/core/src/*.rs` 必须覆盖正常路径、边界空文件、脏数据/坏行、取消中断与协议非法输入测试，使用 `tempfile` 隔离测试文件。
2. **提交前必过门禁**：
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
   - `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`
   - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
