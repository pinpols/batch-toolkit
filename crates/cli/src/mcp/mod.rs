//! OttoK 纯本地 stdio MCP Server（JSON-RPC 2.0 传输、生命周期、并发池、预算、超时与取消）。

pub mod tools;

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use batch_toolkit_core::{new_cancel_token, CancelToken, TaskProgress};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::args::McpDataLevelArg;
use tools::{ToolContext, ToolExecutionError, ToolRuntime};

/// 本服务实现的 MCP 协议版本（向后兼容更高版本的协商降级，如 2025-03-26 → 2024-11-05）。
pub const SUPPORTED_PROTOCOL_VERSION: &str = "2024-11-05";

/// 进度通知最小节流间隔（250 ms），避免刷屏干扰宿主。
const PROGRESS_NOTIFY_INTERVAL: Duration = Duration::from_millis(250);

/// 最小合法单次响应线缆字节上限（确保可容纳完整 JSON-RPC 2.0 `tools/call` 封套与预算元数据）。
pub const MIN_MAX_RESPONSE_BYTES: usize = 256;

/// JSON-RPC 标准错误码。
const ERR_PARSE_ERROR: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;
const ERR_SERVER_BUSY: i64 = -32000;
const ERR_NOT_INITIALIZED: i64 = -32002;
const ERR_REQUEST_CANCELLED: i64 = -32800;

/// 最小截断标记 JSON，用于判定给定请求 `id` 的最小合法线缆响应是否超出 `max_response_bytes`。
const MINIMAL_TRUNCATED_TEXT: &str =
    r#"{"truncated":true,"truncationReason":"max_response_bytes"}"#;

/// MCP Server 启动配置。
#[derive(Debug, Clone)]
pub struct McpServerConfig {
    pub allowed_dirs: Vec<PathBuf>,
    pub unrestricted_paths: bool,
    pub data_level: McpDataLevelArg,
    pub max_response_bytes: usize,
    pub max_session_bytes: u64,
    pub max_concurrent: usize,
    pub max_input_bytes: usize,
}

impl McpServerConfig {
    /// 启动前校验强制安全约束与参数合法性。
    pub fn validate(&self) -> Result<(), String> {
        if self.allowed_dirs.is_empty() && !self.unrestricted_paths {
            return Err(
                "拒绝启动 MCP Server：必须至少指定一个 --allow-dir <DIR>，或显式传入 --unrestricted-paths"
                    .to_string(),
            );
        }
        if self.max_concurrent == 0 {
            return Err("--max-concurrent 必须大于 0".to_string());
        }
        if self.max_response_bytes < MIN_MAX_RESPONSE_BYTES {
            return Err(format!(
                "--max-response-bytes 不能小于 {MIN_MAX_RESPONSE_BYTES}"
            ));
        }
        if self.max_session_bytes < MIN_MAX_RESPONSE_BYTES as u64 {
            return Err(format!(
                "--max-session-bytes 不能小于 {MIN_MAX_RESPONSE_BYTES}"
            ));
        }
        if self.max_input_bytes < 64 {
            return Err("--max-input-bytes 不能小于 64".to_string());
        }
        Ok(())
    }
}

/// JSON-RPC 2.0 请求标识（支持整数或字符串，不允许 null）。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    Int(i64),
    UInt(u64),
    Str(String),
}

impl RequestId {
    fn from_value(val: &Value) -> Option<Self> {
        if let Some(i) = val.as_i64() {
            Some(Self::Int(i))
        } else if let Some(u) = val.as_u64() {
            Some(Self::UInt(u))
        } else {
            val.as_str().map(|s| Self::Str(s.to_string()))
        }
    }

    fn to_value(&self) -> Value {
        match self {
            Self::Int(i) => Value::from(*i),
            Self::UInt(u) => Value::from(*u),
            Self::Str(s) => Value::from(s.clone()),
        }
    }
}

/// MCP 初始化状态机。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LifecycleState {
    Uninitialized,
    Initializing,
    Initialized,
}

/// 线程安全的 JSON-RPC 行写出器（只写 stdout，绝不混入诊断文本）。
struct OutputWriter {
    inner: Mutex<Box<dyn Write + Send>>,
}

impl OutputWriter {
    fn new(writer: Box<dyn Write + Send>) -> Self {
        Self {
            inner: Mutex::new(writer),
        }
    }

    /// 写出已精确序列化并带 `\n` 的单行 JSON-RPC 线缆帧。
    fn write_raw_line(&self, line_with_newline: &str) {
        let mut guard = lock_unpoisoned(&self.inner);
        if let Err(err) = guard.write_all(line_with_newline.as_bytes()) {
            if err.kind() != io::ErrorKind::BrokenPipe {
                eprintln!("ottok mcp: 写出 JSON-RPC 响应失败: {err}");
            }
            return;
        }
        if let Err(err) = guard.flush() {
            if err.kind() != io::ErrorKind::BrokenPipe {
                eprintln!("ottok mcp: 刷新输出缓冲区失败: {err}");
            }
        }
    }

    fn write_json_line(&self, payload: &Value) {
        let Ok(mut line) = serde_json::to_string(payload) else {
            return;
        };
        line.push('\n');
        self.write_raw_line(&line);
    }

    fn send_result(&self, id: &RequestId, result: Value) {
        self.write_json_line(&json!({
            "jsonrpc": "2.0",
            "id": id.to_value(),
            "result": result,
        }));
    }

    fn send_error(
        &self,
        id: Option<&RequestId>,
        code: i64,
        message: impl Into<String>,
        data: Option<Value>,
    ) {
        let id_val = id.map_or(Value::Null, RequestId::to_value);
        let mut err_obj = json!({
            "code": code,
            "message": message.into(),
        });
        if let (Some(extra), Some(map)) = (data, err_obj.as_object_mut()) {
            map.insert("data".to_string(), extra);
        }
        self.write_json_line(&json!({
            "jsonrpc": "2.0",
            "id": id_val,
            "error": err_obj,
        }));
    }

    fn send_notification(&self, method: &str, params: Value) {
        self.write_json_line(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }));
    }
}

/// 活跃请求取消映射表。
struct ActiveRequests {
    tokens: Mutex<HashMap<RequestId, CancelToken>>,
}

impl ActiveRequests {
    fn new() -> Self {
        Self {
            tokens: Mutex::new(HashMap::new()),
        }
    }

    fn register(&self, id: RequestId, token: CancelToken) -> bool {
        let mut map = lock_unpoisoned(&self.tokens);
        if map.contains_key(&id) {
            return false;
        }
        map.insert(id, token);
        true
    }

    fn remove(&self, id: &RequestId) {
        let mut map = lock_unpoisoned(&self.tokens);
        map.remove(id);
    }

    fn cancel_one(&self, id: &RequestId) -> bool {
        let map = lock_unpoisoned(&self.tokens);
        if let Some(token) = map.get(id) {
            token.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    fn cancel_all(&self) {
        let map = lock_unpoisoned(&self.tokens);
        for token in map.values() {
            token.store(true, Ordering::Relaxed);
        }
    }
}

/// RAII 守卫：确保工具任务结束（成功/失败/取消）时必然从活跃表注销。
struct ActiveRequestGuard {
    active: Arc<ActiveRequests>,
    id: RequestId,
}

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.active.remove(&self.id);
    }
}

/// 单线程共享超时看门狗：为全部 10 个工具统一强制执行 `max_duration_ms` 截止时间（使用 `checked_add` 杜绝平台溢出 panic）。
struct DeadlineEntry {
    seq: u64,
    deadline: Instant,
    cancel: CancelToken,
    timed_out: Arc<AtomicBool>,
}

struct WatchdogState {
    next_seq: u64,
    entries: Vec<DeadlineEntry>,
    closed: bool,
}

struct DeadlineWatchdog {
    state: Mutex<WatchdogState>,
    condvar: Condvar,
}

impl DeadlineWatchdog {
    fn new() -> Self {
        Self {
            state: Mutex::new(WatchdogState {
                next_seq: 1,
                entries: Vec::new(),
                closed: false,
            }),
            condvar: Condvar::new(),
        }
    }

    fn register(
        self: &Arc<Self>,
        timeout_ms: u64,
        cancel: CancelToken,
        timed_out: Arc<AtomicBool>,
    ) -> DeadlineGuard {
        let Some(deadline) = Instant::now().checked_add(Duration::from_millis(timeout_ms)) else {
            return DeadlineGuard {
                watchdog: Arc::clone(self),
                seq: 0,
            };
        };
        let mut state = lock_unpoisoned(&self.state);
        if state.closed {
            return DeadlineGuard {
                watchdog: Arc::clone(self),
                seq: 0,
            };
        }
        let seq = state.next_seq;
        state.next_seq = state.next_seq.saturating_add(1);
        state.entries.push(DeadlineEntry {
            seq,
            deadline,
            cancel,
            timed_out,
        });
        self.condvar.notify_one();
        DeadlineGuard {
            watchdog: Arc::clone(self),
            seq,
        }
    }

    fn unregister(&self, seq: u64) {
        if seq == 0 {
            return;
        }
        let mut state = lock_unpoisoned(&self.state);
        state.entries.retain(|e| e.seq != seq);
    }

    fn close(&self) {
        let mut state = lock_unpoisoned(&self.state);
        state.closed = true;
        state.entries.clear();
        self.condvar.notify_all();
    }

    fn run_loop(self: Arc<Self>) {
        let mut state = lock_unpoisoned(&self.state);
        loop {
            if state.closed {
                return;
            }
            let now = Instant::now();
            let mut next_deadline: Option<Instant> = None;
            state.entries.retain(|entry| {
                if now >= entry.deadline {
                    entry.timed_out.store(true, Ordering::Release);
                    entry.cancel.store(true, Ordering::Relaxed);
                    false
                } else {
                    next_deadline = Some(match next_deadline {
                        Some(cur) => cur.min(entry.deadline),
                        None => entry.deadline,
                    });
                    true
                }
            });

            match next_deadline {
                None => {
                    state = wait_unpoisoned(&self.condvar, state);
                }
                Some(dl) => {
                    let wait_dur = dl.saturating_duration_since(Instant::now());
                    if wait_dur.is_zero() {
                        continue;
                    }
                    state = wait_timeout_unpoisoned(&self.condvar, state, wait_dur);
                }
            }
        }
    }
}

struct DeadlineGuard {
    watchdog: Arc<DeadlineWatchdog>,
    seq: u64,
}

impl Drop for DeadlineGuard {
    fn drop(&mut self) {
        self.watchdog.unregister(self.seq);
    }
}

/// 工作池待执行的工具调用任务。
struct ToolJob {
    id: RequestId,
    tool_name: String,
    arguments: Value,
    progress_token: Option<Value>,
    cancel_token: CancelToken,
}

/// 有界并发工作队列状态。
struct WorkQueueState {
    jobs: VecDeque<ToolJob>,
    closed: bool,
}

struct WorkQueue {
    state: Mutex<WorkQueueState>,
    condvar: Condvar,
    max_pending: usize,
}

impl WorkQueue {
    fn new(max_pending: usize) -> Self {
        Self {
            state: Mutex::new(WorkQueueState {
                jobs: VecDeque::new(),
                closed: false,
            }),
            condvar: Condvar::new(),
            max_pending: max_pending.max(1),
        }
    }

    fn try_push(&self, job: ToolJob) -> Result<(), ToolJob> {
        let mut state = lock_unpoisoned(&self.state);
        if state.closed || state.jobs.len() >= self.max_pending {
            return Err(job);
        }
        state.jobs.push_back(job);
        self.condvar.notify_one();
        Ok(())
    }

    fn pop(&self) -> Option<ToolJob> {
        let mut state = lock_unpoisoned(&self.state);
        loop {
            if let Some(job) = state.jobs.pop_front() {
                return Some(job);
            }
            if state.closed {
                return None;
            }
            state = wait_unpoisoned(&self.condvar, state);
        }
    }

    fn close(&self) {
        let mut state = lock_unpoisoned(&self.state);
        state.closed = true;
        self.condvar.notify_all();
    }
}

/// 无界读行防护：单帧结果类型。
#[derive(Debug, PartialEq, Eq)]
enum FrameRead {
    Eof,
    Line,
    TooLarge { discarded_bytes: usize },
}

/// 从 `BufRead` 有界读取一行（不包含尾部 `\r\n` / `\n`），超出 `max_bytes` 时丢弃整行剩余字节而不分配堆内存。
fn read_bounded_frame<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> io::Result<FrameRead> {
    buf.clear();
    let mut oversized = false;
    let mut total_bytes: usize = 0;

    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if total_bytes == 0 {
                return Ok(FrameRead::Eof);
            }
            if oversized {
                return Ok(FrameRead::TooLarge {
                    discarded_bytes: total_bytes,
                });
            }
            strip_trailing_cr(buf);
            return Ok(FrameRead::Line);
        }

        let (chunk_len, found_nl, consume_len) = match available.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos, true, pos + 1),
            None => (available.len(), false, available.len()),
        };

        let chunk = &available[..chunk_len];
        total_bytes = total_bytes.saturating_add(chunk.len());

        if !oversized {
            if buf.len().saturating_add(chunk.len()) > max_bytes {
                oversized = true;
                buf.clear();
            } else {
                buf.extend_from_slice(chunk);
            }
        }

        reader.consume(consume_len);

        if found_nl {
            if oversized {
                return Ok(FrameRead::TooLarge {
                    discarded_bytes: total_bytes,
                });
            }
            strip_trailing_cr(buf);
            return Ok(FrameRead::Line);
        }
    }
}

fn strip_trailing_cr(buf: &mut Vec<u8>) {
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
}

/// MCP 服务共享运行时状态（由工作线程与调度线程共享）。
struct ServerShared {
    config: McpServerConfig,
    runtime: ToolRuntime,
    writer: OutputWriter,
    active: Arc<ActiveRequests>,
    watchdog: Arc<DeadlineWatchdog>,
    session_bytes_used: AtomicU64,
    shutting_down: AtomicBool,
}

/// 启动生产环境的 stdio MCP Server。
pub fn run_mcp_server(config: McpServerConfig) -> Result<(), String> {
    let stdin = BufReader::with_capacity(64 * 1024, io::stdin());
    let stdout: Box<dyn Write + Send> = Box::new(BufWriter::with_capacity(64 * 1024, io::stdout()));
    run_mcp_server_with_io(config, stdin, stdout)
}

/// 使用自定义 IO 流运行 MCP Server（供单测与生产共享同一套状态机与并发池）。
pub fn run_mcp_server_with_io<R: BufRead + Send + 'static>(
    config: McpServerConfig,
    reader: R,
    writer: Box<dyn Write + Send>,
) -> Result<(), String> {
    config.validate()?;
    let runtime = ToolRuntime::new(&config)?;

    let max_concurrent = config.max_concurrent;
    let max_input_bytes = config.max_input_bytes;
    let max_pending = max_concurrent.saturating_mul(4).max(8);

    let watchdog = Arc::new(DeadlineWatchdog::new());
    let watchdog_for_thread = Arc::clone(&watchdog);
    let watchdog_handle = thread::Builder::new()
        .name("ottok-mcp-watchdog".to_string())
        .spawn(move || watchdog_for_thread.run_loop())
        .map_err(|err| format!("创建 MCP 超时看门狗线程失败: {err}"))?;

    let shared = Arc::new(ServerShared {
        config,
        runtime,
        writer: OutputWriter::new(writer),
        active: Arc::new(ActiveRequests::new()),
        watchdog: Arc::clone(&watchdog),
        session_bytes_used: AtomicU64::new(0),
        shutting_down: AtomicBool::new(false),
    });

    let queue = Arc::new(WorkQueue::new(max_pending));
    let mut workers = Vec::with_capacity(max_concurrent);

    for idx in 0..max_concurrent {
        let q = Arc::clone(&queue);
        let s = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name(format!("ottok-mcp-worker-{idx}"))
            .stack_size(8 * 1024 * 1024)
            .spawn(move || worker_loop(q, s))
            .map_err(|err| format!("创建 MCP 工作线程失败: {err}"))?;
        workers.push(handle);
    }

    // 专用 stdin 读取线程：将帧解耦到控制通道，确保读线程只做有界读帧而不阻塞。
    let (frame_tx, frame_rx) = std::sync::mpsc::sync_channel::<StdinEvent>(max_pending.max(16));
    let reader_handle = thread::Builder::new()
        .name("ottok-mcp-stdin".to_string())
        .spawn(move || stdin_reader_loop(reader, max_input_bytes, frame_tx))
        .map_err(|err| format!("创建 MCP stdin 读取线程失败: {err}"))?;

    let mut lifecycle = LifecycleState::Uninitialized;
    while let Ok(event) = frame_rx.recv() {
        match event {
            StdinEvent::Frame(raw_line) => {
                handle_raw_frame(&raw_line, &mut lifecycle, &shared, &queue);
            }
            StdinEvent::TooLarge { discarded_bytes } => {
                shared.writer.send_error(
                    None,
                    ERR_INVALID_REQUEST,
                    format!(
                        "输入帧大小（{discarded_bytes} 字节）超出上限 {} 字节",
                        shared.config.max_input_bytes
                    ),
                    Some(json!({
                        "maxInputBytes": shared.config.max_input_bytes,
                        "discardedBytes": discarded_bytes
                    })),
                );
            }
            StdinEvent::ReadError(err_msg) => {
                eprintln!("ottok mcp: 读取 stdin 失败: {err_msg}");
                break;
            }
            StdinEvent::Eof => {
                break;
            }
        }
    }

    // stdin 到达 EOF：立即广播取消所有在途任务，关闭队列与看门狗，等待全部工作线程完成清理并退出。
    shared.shutting_down.store(true, Ordering::Release);
    shared.active.cancel_all();
    queue.close();
    watchdog.close();

    let _ = reader_handle.join();
    for handle in workers {
        let _ = handle.join();
    }
    let _ = watchdog_handle.join();

    Ok(())
}

enum StdinEvent {
    Frame(Vec<u8>),
    TooLarge { discarded_bytes: usize },
    ReadError(String),
    Eof,
}

fn stdin_reader_loop<R: BufRead>(
    mut reader: R,
    max_input_bytes: usize,
    tx: std::sync::mpsc::SyncSender<StdinEvent>,
) {
    let mut buf = Vec::with_capacity(max_input_bytes.min(16 * 1024));
    loop {
        match read_bounded_frame(&mut reader, &mut buf, max_input_bytes) {
            Ok(FrameRead::Eof) => {
                let _ = tx.send(StdinEvent::Eof);
                break;
            }
            Ok(FrameRead::TooLarge { discarded_bytes }) => {
                if tx.send(StdinEvent::TooLarge { discarded_bytes }).is_err() {
                    break;
                }
            }
            Ok(FrameRead::Line) => {
                if buf.iter().all(|b| b.is_ascii_whitespace()) {
                    continue;
                }
                if tx.send(StdinEvent::Frame(buf.clone())).is_err() {
                    break;
                }
            }
            Err(err) => {
                let _ = tx.send(StdinEvent::ReadError(err.to_string()));
                break;
            }
        }
    }
}

/// 检查带有该 `id` 的最小合法 JSON-RPC 响应是否能严格装入 `max_response_bytes`。
fn request_id_fits_response_budget(id: &RequestId, max_response_bytes: usize) -> bool {
    build_wire_frame(id, MINIMAL_TRUNCATED_TEXT, false).len() <= max_response_bytes
}

fn handle_raw_frame(
    raw_bytes: &[u8],
    lifecycle: &mut LifecycleState,
    shared: &Arc<ServerShared>,
    queue: &Arc<WorkQueue>,
) {
    let parsed: Value = match serde_json::from_slice(raw_bytes) {
        Ok(val) => val,
        Err(err) => {
            shared
                .writer
                .send_error(None, ERR_PARSE_ERROR, format!("JSON 解析失败: {err}"), None);
            return;
        }
    };

    let Some(obj) = parsed.as_object() else {
        shared.writer.send_error(
            None,
            ERR_INVALID_REQUEST,
            "JSON-RPC 报文必须为 JSON 对象",
            None,
        );
        return;
    };

    let has_id_field = obj.contains_key("id");
    let id = obj.get("id").and_then(RequestId::from_value);
    if has_id_field && id.is_none() {
        shared.writer.send_error(
            None,
            ERR_INVALID_REQUEST,
            "JSON-RPC id 必须为整数或字符串，不得为 null 或其他类型",
            None,
        );
        return;
    }

    // 超长字符串请求 id 若导致最小合法响应帧仍超出 max_response_bytes，则以 id=null 拒绝，确保线缆帧严格 <= max_response_bytes。
    if let Some(ref req_id) = id {
        if !request_id_fits_response_budget(req_id, shared.config.max_response_bytes) {
            shared.writer.send_error(
                None,
                ERR_INVALID_REQUEST,
                "Invalid Request: request id exceeds response budget",
                None,
            );
            return;
        }
    }

    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        shared.writer.send_error(
            id.as_ref(),
            ERR_INVALID_REQUEST,
            "JSON-RPC 协议版本必须为 \"2.0\"",
            None,
        );
        return;
    }

    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        shared.writer.send_error(
            id.as_ref(),
            ERR_INVALID_REQUEST,
            "缺少合法的字符串字段 method",
            None,
        );
        return;
    };

    let params = obj.get("params").cloned().unwrap_or(Value::Null);

    match method {
        "initialize" => handle_initialize(id.as_ref(), &params, lifecycle, shared),
        "notifications/initialized" => {
            if *lifecycle == LifecycleState::Initializing {
                *lifecycle = LifecycleState::Initialized;
            }
        }
        "ping" => {
            if let Some(req_id) = id.as_ref() {
                shared.writer.send_result(req_id, json!({}));
            }
        }
        "notifications/cancelled" => {
            if let Some(target_id) = params.get("requestId").and_then(RequestId::from_value) {
                shared.active.cancel_one(&target_id);
            }
        }
        "tools/list" => {
            let Some(req_id) = id.as_ref() else {
                return;
            };
            if *lifecycle != LifecycleState::Initialized {
                shared.writer.send_error(
                    Some(req_id),
                    ERR_NOT_INITIALIZED,
                    "服务尚未完成初始化，请先执行 initialize 与 notifications/initialized",
                    None,
                );
                return;
            }
            let tools_json = shared.runtime.list_tools_json();
            shared
                .writer
                .send_result(req_id, json!({ "tools": tools_json }));
        }
        "tools/call" => {
            let Some(req_id) = id else {
                return;
            };
            if *lifecycle != LifecycleState::Initialized {
                shared.writer.send_error(
                    Some(&req_id),
                    ERR_NOT_INITIALIZED,
                    "服务尚未完成初始化，请先执行 initialize 与 notifications/initialized",
                    None,
                );
                return;
            }
            dispatch_tool_call(req_id, &params, shared, queue);
        }
        other => {
            // JSON-RPC 2.0：未知通知静默忽略，未知请求返回 -32601。
            if let Some(req_id) = id.as_ref() {
                if *lifecycle != LifecycleState::Initialized {
                    shared.writer.send_error(
                        Some(req_id),
                        ERR_NOT_INITIALIZED,
                        "服务尚未完成初始化",
                        None,
                    );
                } else {
                    shared.writer.send_error(
                        Some(req_id),
                        ERR_METHOD_NOT_FOUND,
                        format!("不支持的 MCP 方法: {other}"),
                        None,
                    );
                }
            }
        }
    }
}

fn handle_initialize(
    id: Option<&RequestId>,
    params: &Value,
    lifecycle: &mut LifecycleState,
    shared: &Arc<ServerShared>,
) {
    let Some(req_id) = id else {
        return;
    };
    if *lifecycle != LifecycleState::Uninitialized {
        shared.writer.send_error(
            Some(req_id),
            ERR_INVALID_REQUEST,
            "initialize 不可重复调用",
            None,
        );
        return;
    }

    // 按 MCP 规范进行协议版本协商：支持 2024-11-05；宿主发来更新版本（如 2025-03-26）时优雅降级返回 2024-11-05。
    let _client_version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(SUPPORTED_PROTOCOL_VERSION);

    *lifecycle = LifecycleState::Initializing;
    shared.writer.send_result(
        req_id,
        json!({
            "protocolVersion": SUPPORTED_PROTOCOL_VERSION,
            "capabilities": {
                "tools": {
                    "listChanged": false
                }
            },
            "serverInfo": {
                "name": "ottok-mcp",
                "version": env!("CARGO_PKG_VERSION")
            }
        }),
    );
}

fn dispatch_tool_call(
    req_id: RequestId,
    params: &Value,
    shared: &Arc<ServerShared>,
    queue: &Arc<WorkQueue>,
) {
    let Some(params_obj) = params.as_object() else {
        shared.writer.send_error(
            Some(&req_id),
            ERR_INVALID_PARAMS,
            "tools/call 的 params 必须为 JSON 对象",
            None,
        );
        return;
    };

    let Some(tool_name) = params_obj.get("name").and_then(Value::as_str) else {
        shared.writer.send_error(
            Some(&req_id),
            ERR_INVALID_PARAMS,
            "tools/call 缺少字符串字段 name",
            None,
        );
        return;
    };

    let arguments = match params_obj.get("arguments") {
        None | Some(Value::Null) => json!({}),
        Some(val) if val.is_object() => val.clone(),
        Some(_) => {
            shared.writer.send_error(
                Some(&req_id),
                ERR_INVALID_PARAMS,
                "tools/call 的 arguments 必须为 JSON 对象",
                None,
            );
            return;
        }
    };

    let progress_token = params_obj
        .get("_meta")
        .and_then(Value::as_object)
        .and_then(|meta| meta.get("progressToken"))
        .filter(|v| v.is_string() || v.is_number())
        .cloned();

    let cancel_token = new_cancel_token();
    if !shared.active.register(req_id.clone(), cancel_token.clone()) {
        shared.writer.send_error(
            Some(&req_id),
            ERR_INVALID_REQUEST,
            "重复的活跃请求 ID",
            None,
        );
        return;
    }

    let job = ToolJob {
        id: req_id.clone(),
        tool_name: tool_name.to_string(),
        arguments,
        progress_token,
        cancel_token,
    };

    if queue.try_push(job).is_err() {
        shared.active.remove(&req_id);
        shared.writer.send_error(
            Some(&req_id),
            ERR_SERVER_BUSY,
            "MCP 工作队列已满，请稍后重试",
            None,
        );
    }
}

fn worker_loop(queue: Arc<WorkQueue>, shared: Arc<ServerShared>) {
    while let Some(job) = queue.pop() {
        execute_tool_job(job, &shared);
    }
}

fn execute_tool_job(job: ToolJob, shared: &Arc<ServerShared>) {
    let _guard = ActiveRequestGuard {
        active: Arc::clone(&shared.active),
        id: job.id.clone(),
    };

    if job.cancel_token.load(Ordering::Relaxed) {
        if !shared.shutting_down.load(Ordering::Acquire) {
            shared
                .writer
                .send_error(Some(&job.id), ERR_REQUEST_CANCELLED, "请求已取消", None);
        }
        return;
    }

    // 执行工具前先预检会话累计响应字节配额，避免配额耗尽后仍白白消耗磁盘与 CPU。
    let min_wire_bytes = build_wire_frame(&job.id, "{}", false).len() as u64;
    let current_used = shared.session_bytes_used.load(Ordering::Acquire);
    if current_used.saturating_add(min_wire_bytes) > shared.config.max_session_bytes {
        send_tool_error_frame(
            shared,
            &job.id,
            "SESSION_BUDGET_EXCEEDED",
            &format!(
                "会话累计响应字节配额已耗尽（已用 {current_used} / 上限 {} 字节）",
                shared.config.max_session_bytes
            ),
        );
        return;
    }

    let timeout_ms = shared
        .runtime
        .effective_timeout_ms(&job.tool_name, &job.arguments);
    let timed_out = Arc::new(AtomicBool::new(false));
    let _deadline_guard = shared.watchdog.register(
        timeout_ms,
        Arc::clone(&job.cancel_token),
        Arc::clone(&timed_out),
    );

    let mut last_notify = Instant::now()
        .checked_sub(PROGRESS_NOTIFY_INTERVAL)
        .unwrap_or_else(Instant::now);
    let progress_token = job.progress_token.clone();
    let shared_for_cb = Arc::clone(shared);
    let mut progress_cb = move |p: TaskProgress| {
        let Some(ref token) = progress_token else {
            return;
        };
        let now = Instant::now();
        if !p.done && now.duration_since(last_notify) < PROGRESS_NOTIFY_INTERVAL {
            return;
        }
        last_notify = now;
        shared_for_cb.writer.send_notification(
            "notifications/progress",
            json!({
                "progressToken": token,
                "progress": p.bytes_processed,
                "total": p.total_bytes,
            }),
        );
    };

    let ctx = ToolContext {
        max_response_bytes: shared.config.max_response_bytes,
        cancel: &job.cancel_token,
        on_progress: &mut progress_cb,
    };

    let outcome = shared
        .runtime
        .execute_tool(&job.tool_name, &job.arguments, ctx);

    // 若是在 stdin EOF 停机过程中被强制取消，静默结束即可。
    if shared.shutting_down.load(Ordering::Acquire) {
        return;
    }

    if timed_out.load(Ordering::Acquire) {
        send_tool_error_frame(
            shared,
            &job.id,
            "DEADLINE_EXCEEDED",
            &format!("工具执行超时（上限 {timeout_ms} ms），已中止流式扫描"),
        );
        return;
    }

    if job.cancel_token.load(Ordering::Relaxed) {
        shared
            .writer
            .send_error(Some(&job.id), ERR_REQUEST_CANCELLED, "请求已取消", None);
        return;
    }

    match outcome {
        Ok(value) => {
            let (wire_line, _was_truncated, is_budget_error) = enforce_wire_response_budget_detail(
                &job.id,
                value,
                false,
                shared.config.max_response_bytes,
            );
            if is_budget_error {
                shared.writer.write_raw_line(&wire_line);
                return;
            }
            let wire_bytes = wire_line.len() as u64;
            match try_reserve_session_bytes(
                &shared.session_bytes_used,
                shared.config.max_session_bytes,
                wire_bytes,
            ) {
                Ok(_) => {
                    shared.writer.write_raw_line(&wire_line);
                }
                Err(used) => {
                    send_tool_error_frame(
                        shared,
                        &job.id,
                        "SESSION_BUDGET_EXCEEDED",
                        &format!(
                            "会话累计响应字节配额已耗尽（已用 {used} / 上限 {} 字节，本次需 {wire_bytes} 字节）",
                            shared.config.max_session_bytes
                        ),
                    );
                }
            }
        }
        Err(ToolExecutionError::Cancelled) => {
            shared
                .writer
                .send_error(Some(&job.id), ERR_REQUEST_CANCELLED, "请求已取消", None);
        }
        Err(ToolExecutionError::Domain { code, message }) => {
            send_tool_error_frame(shared, &job.id, &code, &message);
        }
    }
}

fn send_tool_error_frame(shared: &ServerShared, id: &RequestId, code: &str, message: &str) {
    let payload = json!({
        "errorCode": code,
        "message": message,
    });
    let (wire_line, _) =
        enforce_wire_response_budget(id, payload, true, shared.config.max_response_bytes);
    shared.writer.write_raw_line(&wire_line);
}

fn try_reserve_session_bytes(used: &AtomicU64, limit: u64, delta: u64) -> Result<u64, u64> {
    let mut current = used.load(Ordering::Relaxed);
    loop {
        let next = current.saturating_add(delta);
        if next > limit {
            return Err(current);
        }
        match used.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => return Ok(next),
            Err(actual) => current = actual,
        }
    }
}

/// 构造单行最终线缆 JSON-RPC 2.0 `tools/call` 响应（含末尾 `\n`）。
fn build_wire_frame(id: &RequestId, text: &str, is_error: bool) -> String {
    let frame = json!({
        "jsonrpc": "2.0",
        "id": id.to_value(),
        "result": {
            "content": [{
                "type": "text",
                "text": text,
            }],
            "isError": is_error,
        },
    });
    let mut line = serde_json::to_string(&frame).unwrap_or_else(|_| {
        "{\"jsonrpc\":\"2.0\",\"id\":null,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"{}\"}],\"isError\":true}}".to_string()
    });
    line.push('\n');
    line
}

/// 识别 `data` 对象中的主集合键及其初始元素数，以便线缆裁剪后精确重算 `returnedLines` / `omittedItems`。
const PRIMARY_COLLECTION_KEYS: [&str; 7] = [
    "lines",
    "matches",
    "diffs",
    "issues",
    "items",
    "topErrors",
    "columns",
];

fn capture_primary_collection(value: &Value) -> Option<(&'static str, usize)> {
    let data = value.get("data")?.as_object()?;
    for &key in &PRIMARY_COLLECTION_KEYS {
        if let Some(arr) = data.get(key).and_then(Value::as_array) {
            return Some((key, arr.len()));
        }
    }
    None
}

/// 保证最终序列化后的完整 JSON-RPC 线缆帧（含引号转义、JSON-RPC 封套与 `\n`）严格不超过 `max_wire_bytes`：
/// 1. 优先结构化裁剪数组并同步重算 `budget` 与 `data` 中的全部计数元数据；
/// 2. 仅允许截断显式白名单内的自由文本字段（绝不破坏 `sha256`、`checksumValue`、`fileName` 等结构化/密码学字段）；
/// 3. 若完整结构化载荷仍超出上限，绝不伪造成功或损坏字段，而是返回显式 `isError: true`（`RESPONSE_BUDGET_TOO_SMALL`）。
pub fn enforce_wire_response_budget(
    id: &RequestId,
    value: Value,
    is_error: bool,
    max_wire_bytes: usize,
) -> (String, bool) {
    let (wire, truncated, _) =
        enforce_wire_response_budget_detail(id, value, is_error, max_wire_bytes);
    (wire, truncated)
}

fn enforce_wire_response_budget_detail(
    id: &RequestId,
    mut value: Value,
    is_error: bool,
    max_wire_bytes: usize,
) -> (String, bool, bool) {
    if let Ok(text) = serde_json::to_string(&value) {
        let wire = build_wire_frame(id, &text, is_error);
        if wire.len() <= max_wire_bytes {
            return (wire, false, false);
        }
    }

    let initial_primary = capture_primary_collection(&value);
    let initial_omitted = value
        .get("budget")
        .and_then(|b| b.get("omittedItems"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    sync_budget_metadata(
        &mut value,
        initial_primary,
        initial_omitted,
        "max_response_bytes",
    );

    // 1. 优先对数组字段逐步裁剪（大数组折半，小数组逐项弹出以尽量多保留有效记录），每步同步重算元数据。
    for _ in 0..48 {
        if let Ok(text) = serde_json::to_string(&value) {
            let wire = build_wire_frame(id, &text, is_error);
            if wire.len() <= max_wire_bytes {
                return (wire, true, false);
            }
        }
        if !shrink_largest_array(&mut value) {
            break;
        }
        sync_budget_metadata(
            &mut value,
            initial_primary,
            initial_omitted,
            "max_response_bytes",
        );
    }

    // 2. 仅截断白名单内的自由文本字段（严禁破坏 sha256 / checksumValue / 枚举 / 标识 / 时间戳等结构化字段）。
    for _ in 0..32 {
        if let Ok(text) = serde_json::to_string(&value) {
            let wire = build_wire_frame(id, &text, is_error);
            if wire.len() <= max_wire_bytes {
                return (wire, true, false);
            }
        }
        if !shrink_longest_free_text_string(&mut value) {
            break;
        }
        sync_budget_metadata(
            &mut value,
            initial_primary,
            initial_omitted,
            "max_response_bytes",
        );
    }

    let required_bytes = serde_json::to_string(&value)
        .map(|text| build_wire_frame(id, &text, is_error).len())
        .unwrap_or(max_wire_bytes.saturating_add(1));

    // 3. 若完整结构化响应仍无法装入 max_wire_bytes：绝不损坏结构化字段或返回假成功，显式返回 isError: true。
    if !is_error {
        return (
            build_budget_too_small_wire(id, required_bytes, max_wire_bytes),
            true,
            true,
        );
    }

    // 4. 错误帧自身超限时，保留 errorCode 紧凑错误帧并严格保证 <= max_wire_bytes。
    let err_code = value
        .get("errorCode")
        .and_then(Value::as_str)
        .unwrap_or("TOOL_ERROR");
    if let Ok(compact_err) = serde_json::to_string(&json!({ "errorCode": err_code })) {
        let wire = build_wire_frame(id, &compact_err, true);
        if wire.len() <= max_wire_bytes {
            return (wire, true, true);
        }
    }

    let fallback_err = build_wire_frame(id, r#"{"errorCode":"TOOL_ERROR"}"#, true);
    if fallback_err.len() <= max_wire_bytes {
        return (fallback_err, true, true);
    }

    // 极端纵深兜底：仅当调用方绕过入口校验传入超长 id 时退化为 id=null 错误帧，保证绝对不超过 max_wire_bytes。
    let id_null_fallback =
        "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"response budget exceeded\"}}\n";
    (id_null_fallback.to_string(), true, true)
}

fn build_budget_too_small_wire(
    id: &RequestId,
    required_bytes: usize,
    max_wire_bytes: usize,
) -> String {
    let full = json!({
        "errorCode": "RESPONSE_BUDGET_TOO_SMALL",
        "message": format!(
            "结构化响应最小需要 {required_bytes} 字节，超出 --max-response-bytes={max_wire_bytes} 上限，请调大 --max-response-bytes"
        ),
        "requiredBytes": required_bytes,
        "maxResponseBytes": max_wire_bytes,
    });
    if let Ok(text) = serde_json::to_string(&full) {
        let wire = build_wire_frame(id, &text, true);
        if wire.len() <= max_wire_bytes {
            return wire;
        }
    }

    let compact = json!({
        "errorCode": "RESPONSE_BUDGET_TOO_SMALL",
        "requiredBytes": required_bytes,
        "maxResponseBytes": max_wire_bytes,
    });
    if let Ok(text) = serde_json::to_string(&compact) {
        let wire = build_wire_frame(id, &text, true);
        if wire.len() <= max_wire_bytes {
            return wire;
        }
    }

    let minimal = r#"{"errorCode":"RESPONSE_BUDGET_TOO_SMALL"}"#;
    let wire_minimal = build_wire_frame(id, minimal, true);
    if wire_minimal.len() <= max_wire_bytes {
        return wire_minimal;
    }

    "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"response budget too small\"}}\n"
        .to_string()
}

/// 裁剪后重算 `data` 与 `budget` 的全部一致性元数据，确保声明值与实际保留数组/字节数严格一致。
fn sync_budget_metadata(
    value: &mut Value,
    initial_primary: Option<(&'static str, usize)>,
    initial_omitted: u64,
    reason: &str,
) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };

    let mut remaining_lines_opt: Option<usize> = None;
    let mut dropped_items: usize = 0;
    let mut serialized_data_bytes: usize = 0;

    if let Some(data_val) = obj.get_mut("data") {
        if let Some(data_obj) = data_val.as_object_mut() {
            let mut lines_byte_sum: Option<usize> = None;
            if let Some((key, orig_len)) = initial_primary {
                if let Some(arr) = data_obj.get(key).and_then(Value::as_array) {
                    let rem = arr.len();
                    dropped_items = orig_len.saturating_sub(rem);
                    remaining_lines_opt = Some(rem);
                    if key == "lines" {
                        lines_byte_sum =
                            Some(arr.iter().filter_map(Value::as_str).map(str::len).sum());
                    }
                }
            }
            if let Some(rem) = remaining_lines_opt {
                if data_obj.contains_key("returnedLines") {
                    data_obj.insert("returnedLines".to_string(), json!(rem));
                }
            }
            if data_obj.contains_key("truncated") {
                data_obj.insert("truncated".to_string(), Value::Bool(true));
            }
            if data_obj.contains_key("truncationReason") {
                data_obj.insert(
                    "truncationReason".to_string(),
                    Value::String(reason.to_string()),
                );
            }
            if dropped_items > 0 && data_obj.contains_key("hasMore") {
                data_obj.insert("hasMore".to_string(), Value::Bool(true));
            }
            if let Some(line_bytes) = lines_byte_sum {
                if data_obj.contains_key("returnedBytes") {
                    data_obj.insert("returnedBytes".to_string(), json!(line_bytes));
                }
            }
            serialized_data_bytes = serde_json::to_vec(&Value::Object(data_obj.clone()))
                .map(|v| v.len())
                .unwrap_or(0);
            if lines_byte_sum.is_none() && data_obj.contains_key("returnedBytes") {
                data_obj.insert("returnedBytes".to_string(), json!(serialized_data_bytes));
                serialized_data_bytes = serde_json::to_vec(&Value::Object(data_obj.clone()))
                    .map(|v| v.len())
                    .unwrap_or(serialized_data_bytes);
            }
        }
    }

    if let Some(budget) = obj.get_mut("budget").and_then(Value::as_object_mut) {
        budget.insert("truncated".to_string(), Value::Bool(true));
        budget.insert("returnedBytes".to_string(), json!(serialized_data_bytes));
        if let Some(rem) = remaining_lines_opt {
            budget.insert("returnedLines".to_string(), json!(rem));
        }
        budget.insert(
            "omittedItems".to_string(),
            json!(initial_omitted.saturating_add(dropped_items as u64)),
        );
    }

    obj.insert(
        "truncationReason".to_string(),
        Value::String(reason.to_string()),
    );
}

fn shrink_largest_array(root: &mut Value) -> bool {
    let mut best_len = 0usize;
    find_max_array_len(root, &mut best_len);
    if best_len == 0 {
        return false;
    }
    shrink_first_array_of_len(root, best_len)
}

fn find_max_array_len(val: &Value, best: &mut usize) {
    match val {
        Value::Array(arr) => {
            if arr.len() > *best {
                *best = arr.len();
            }
            for item in arr {
                find_max_array_len(item, best);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                find_max_array_len(v, best);
            }
        }
        _ => {}
    }
}

fn shrink_first_array_of_len(val: &mut Value, target_len: usize) -> bool {
    match val {
        Value::Array(arr) => {
            if arr.len() == target_len {
                let new_len = if arr.len() > 8 {
                    arr.len() / 2
                } else {
                    arr.len().saturating_sub(1)
                };
                arr.truncate(new_len);
                return true;
            }
            for item in arr.iter_mut() {
                if shrink_first_array_of_len(item, target_len) {
                    return true;
                }
            }
            false
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                if shrink_first_array_of_len(v, target_len) {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

/// 仅显式白名单内的自由文本字段允许被截断；所有结构化/密码学/枚举/标识/时间戳字段严禁破坏。
fn is_truncatable_free_text_key(key: &str) -> bool {
    matches!(
        key,
        "lines"
            | "snippet"
            | "detail"
            | "preview"
            | "sampleSnippet"
            | "fingerprint"
            | "message"
            | "mismatches"
            | "leftValue"
            | "rightValue"
            | "value"
            | "summary"
            | "description"
    )
}

fn shrink_longest_free_text_string(root: &mut Value) -> bool {
    let mut best_len = 0usize;
    find_max_free_text_string_len(root, None, &mut best_len);
    if best_len <= 24 {
        return false;
    }
    shrink_first_free_text_string_of_len(root, None, best_len)
}

fn find_max_free_text_string_len(val: &Value, parent_key: Option<&str>, best: &mut usize) {
    match val {
        Value::String(s) => {
            if parent_key.is_some_and(is_truncatable_free_text_key) && s.len() > *best {
                *best = s.len();
            }
        }
        Value::Array(arr) => {
            for item in arr {
                find_max_free_text_string_len(item, parent_key, best);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                find_max_free_text_string_len(v, Some(k.as_str()), best);
            }
        }
        _ => {}
    }
}

fn shrink_first_free_text_string_of_len(
    val: &mut Value,
    parent_key: Option<&str>,
    target_len: usize,
) -> bool {
    match val {
        Value::String(s) => {
            if parent_key.is_some_and(is_truncatable_free_text_key) && s.len() == target_len {
                let new_limit = (s.len() / 2).max(12);
                let cut = floor_utf8_boundary(s, new_limit);
                s.truncate(cut);
                s.push_str("...[truncated]");
                return true;
            }
            false
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                if shrink_first_free_text_string_of_len(item, parent_key, target_len) {
                    return true;
                }
            }
            false
        }
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if shrink_first_free_text_string_of_len(v, Some(k.as_str()), target_len) {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

/// 查找不超过 `max_bytes` 的最大合法 UTF-8 字符边界字节偏移。
pub fn floor_utf8_boundary(s: &str, max_bytes: usize) -> usize {
    if max_bytes >= s.len() {
        return s.len();
    }
    let mut idx = max_bytes;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn wait_unpoisoned<'a, T>(condvar: &Condvar, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
    match condvar.wait(guard) {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn wait_timeout_unpoisoned<'a, T>(
    condvar: &Condvar,
    guard: MutexGuard<'a, T>,
    dur: Duration,
) -> MutexGuard<'a, T> {
    match condvar.wait_timeout(guard, dur) {
        Ok((g, _)) => g,
        Err(poisoned) => poisoned.into_inner().0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn read_bounded_frame_handles_normal_crlf_and_oversized_without_oom() {
        let input = b"{\"a\":1}\r\n0123456789ABCDEF\n{\"b\":2}\n";
        let mut cursor = Cursor::new(&input[..]);
        let mut buf = Vec::new();

        assert_eq!(
            read_bounded_frame(&mut cursor, &mut buf, 10).unwrap(),
            FrameRead::Line
        );
        assert_eq!(buf, b"{\"a\":1}");

        assert_eq!(
            read_bounded_frame(&mut cursor, &mut buf, 10).unwrap(),
            FrameRead::TooLarge {
                discarded_bytes: 16
            }
        );

        assert_eq!(
            read_bounded_frame(&mut cursor, &mut buf, 10).unwrap(),
            FrameRead::Line
        );
        assert_eq!(buf, b"{\"b\":2}");

        assert_eq!(
            read_bounded_frame(&mut cursor, &mut buf, 10).unwrap(),
            FrameRead::Eof
        );
    }

    #[test]
    fn enforce_wire_response_budget_bounds_frame_and_recomputes_metadata_across_caps() {
        let lines: Vec<String> = (0..40)
            .map(|i| format!("\"quoted-{i:02}\":\"{}\"", "x".repeat(40)))
            .collect();
        let orig_bytes: usize = lines.iter().map(String::len).sum();
        let orig_count = lines.len();

        for cap in [850usize, 1024, 1500, 2100, 2400] {
            let payload = json!({
                "tool": "ottok_preview",
                "dataLevel": "MASKED",
                "redactionCount": 0,
                "budget": {
                    "truncated": false,
                    "returnedBytes": orig_bytes,
                    "returnedLines": orig_count,
                    "omittedItems": 0,
                    "dataLevel": "MASKED"
                },
                "data": {
                    "fileName": "q.csv",
                    "detectedEncoding": "UTF-8",
                    "startLine": 1,
                    "lines": lines.clone(),
                    "hasMore": false,
                    "truncated": false,
                    "truncatedLines": 0,
                    "returnedBytes": orig_bytes,
                    "returnedLines": orig_count,
                    "truncationReason": null
                }
            });
            let id = RequestId::Int(42);
            let (wire, truncated) = enforce_wire_response_budget(&id, payload, false, cap);
            assert!(truncated, "cap={cap} should truncate");
            assert!(
                wire.len() <= cap,
                "wire frame {} exceeded cap {cap}: {wire}",
                wire.len()
            );
            let outer: Value = serde_json::from_str(wire.trim()).unwrap();
            let inner_text = outer["result"]["content"][0]["text"].as_str().unwrap();
            let parsed: Value = serde_json::from_str(inner_text).unwrap();
            assert_eq!(parsed["tool"], "ottok_preview");
            assert_eq!(parsed["dataLevel"], "MASKED");
            assert_eq!(parsed["budget"]["truncated"], true);
            assert_eq!(parsed["truncationReason"], "max_response_bytes");

            if let Some(actual_lines) = parsed["data"]["lines"].as_array() {
                let actual_count = actual_lines.len();
                let actual_bytes: usize = actual_lines
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::len)
                    .sum();
                assert_eq!(
                    parsed["budget"]["returnedLines"].as_u64(),
                    Some(actual_count as u64),
                    "cap={cap} budget.returnedLines mismatch"
                );
                assert_eq!(
                    parsed["data"]["returnedLines"].as_u64(),
                    Some(actual_count as u64),
                    "cap={cap} data.returnedLines mismatch"
                );
                let expected_data_json_bytes = serde_json::to_vec(&parsed["data"]).unwrap().len();
                assert_eq!(
                    parsed["budget"]["returnedBytes"].as_u64(),
                    Some(expected_data_json_bytes as u64),
                    "cap={cap} budget.returnedBytes mismatch"
                );
                assert_eq!(
                    parsed["data"]["returnedBytes"].as_u64(),
                    Some(actual_bytes as u64),
                    "cap={cap} data.returnedBytes mismatch"
                );
                assert_eq!(
                    parsed["budget"]["omittedItems"].as_u64(),
                    Some((orig_count - actual_count) as u64),
                    "cap={cap} omittedItems mismatch"
                );
                assert_eq!(parsed["data"]["truncated"], true);
                if actual_count < orig_count {
                    assert_eq!(parsed["data"]["hasMore"], true);
                }
            }
        }
    }

    #[test]
    fn enforce_wire_response_budget_never_truncates_sha256_and_returns_budget_too_small() {
        let sha = "6e7309dd22422c5315b3a7f902e01540a5b2d7c89f1e2a3b4c5d6e7f8a9b0c1d";
        let payload = json!({
            "tool": "ottok_inspect",
            "dataLevel": "MASKED",
            "redactionCount": 0,
            "budget": {
                "truncated": false,
                "returnedBytes": 350,
                "returnedLines": 0,
                "omittedItems": 0,
                "dataLevel": "MASKED"
            },
            "data": {
                "fileName": "orders_2026.csv",
                "byteSize": 1024,
                "lineCount": 10,
                "blankLines": 0,
                "hasUtf8Bom": false,
                "lineEnding": "LF",
                "invalidUtf8Lines": 0,
                "formatMismatchLines": 0,
                "expectedColumns": 5,
                "sha256": sha,
                "healthy": true,
                "elapsedMs": 1,
                "issues": []
            }
        });
        let id = RequestId::Int(77);

        // Exact intact wire frame fits at 800 B with full 64-hex sha256 intact
        let (ok_wire, ok_trunc) = enforce_wire_response_budget(&id, payload.clone(), false, 800);
        assert!(!ok_trunc);
        let ok_outer: Value = serde_json::from_str(ok_wire.trim()).unwrap();
        assert_eq!(ok_outer["result"]["isError"], false);
        let ok_inner: Value =
            serde_json::from_str(ok_outer["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(ok_inner["data"]["sha256"], sha);

        // Tighter than intact wire frame (~600 B): must NEVER truncate sha256; return explicit isError: true
        for cap in [550usize, 400, 256] {
            let (wire, truncated) = enforce_wire_response_budget(&id, payload.clone(), false, cap);
            assert!(truncated, "cap={cap} must exceed intact wire size");
            assert!(
                wire.len() <= cap,
                "cap={cap}: wire frame {} exceeded cap: {wire}",
                wire.len()
            );
            let outer: Value = serde_json::from_str(wire.trim()).unwrap();
            assert_eq!(
                outer["result"]["isError"], true,
                "cap={cap}: intact structured response over budget must return isError: true, got {outer}"
            );
            let text = outer["result"]["content"][0]["text"].as_str().unwrap();
            assert!(
                !text.contains("...[truncated]"),
                "cap={cap}: structured fields must NEVER be truncated: {text}"
            );
            let parsed: Value = serde_json::from_str(text).unwrap();
            assert_eq!(parsed["errorCode"], "RESPONSE_BUDGET_TOO_SMALL");
        }
    }

    #[test]
    fn long_request_id_exceeding_response_budget_returns_bounded_invalid_request() {
        let long_id = "R".repeat(200);
        let req = format!("{{\"jsonrpc\":\"2.0\",\"id\":\"{long_id}\",\"method\":\"ping\"}}\n");

        let shared_out = Arc::new(Mutex::new(Vec::<u8>::new()));
        struct VecWriter(Arc<Mutex<Vec<u8>>>);
        impl Write for VecWriter {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                let mut g = lock_unpoisoned(&self.0);
                g.extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let cfg = McpServerConfig {
            allowed_dirs: Vec::new(),
            unrestricted_paths: true,
            data_level: McpDataLevelArg::Masked,
            max_response_bytes: 256,
            max_session_bytes: 4_194_304,
            max_concurrent: 2,
            max_input_bytes: 1_048_576,
        };

        run_mcp_server_with_io(
            cfg,
            Cursor::new(req.into_bytes()),
            Box::new(VecWriter(Arc::clone(&shared_out))),
        )
        .unwrap();

        let output = String::from_utf8(lock_unpoisoned(&shared_out).clone()).unwrap();
        assert!(
            output.len() <= 256,
            "emitted wire line {} bytes exceeded 256 cap: {output}",
            output.len()
        );
        let resp: Value = serde_json::from_str(output.trim()).unwrap();
        assert!(resp["id"].is_null());
        assert_eq!(resp["error"]["code"], ERR_INVALID_REQUEST);
    }

    #[test]
    fn config_refuses_startup_without_allow_dir_or_unrestricted() {
        let cfg = McpServerConfig {
            allowed_dirs: Vec::new(),
            unrestricted_paths: false,
            data_level: McpDataLevelArg::Masked,
            max_response_bytes: 65_536,
            max_session_bytes: 4_194_304,
            max_concurrent: 4,
            max_input_bytes: 1_048_576,
        };
        assert!(cfg.validate().is_err());

        let tiny_cfg = McpServerConfig {
            allowed_dirs: Vec::new(),
            unrestricted_paths: true,
            data_level: McpDataLevelArg::Masked,
            max_response_bytes: 64,
            max_session_bytes: 4_194_304,
            max_concurrent: 4,
            max_input_bytes: 1_048_576,
        };
        assert!(tiny_cfg.validate().is_err());
    }

    #[test]
    fn lifecycle_negotiation_pre_init_rejection_null_id_and_ping() {
        let requests = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{},\"clientInfo\":{\"name\":\"test\",\"version\":\"1.0\"}}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/list\"}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/list\"}\n",
        );

        let shared_out = Arc::new(Mutex::new(Vec::<u8>::new()));
        struct VecWriter(Arc<Mutex<Vec<u8>>>);
        impl Write for VecWriter {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                let mut g = lock_unpoisoned(&self.0);
                g.extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let cfg = McpServerConfig {
            allowed_dirs: Vec::new(),
            unrestricted_paths: true,
            data_level: McpDataLevelArg::Masked,
            max_response_bytes: 65_536,
            max_session_bytes: 4_194_304,
            max_concurrent: 2,
            max_input_bytes: 1_048_576,
        };

        run_mcp_server_with_io(
            cfg,
            Cursor::new(requests.as_bytes().to_vec()),
            Box::new(VecWriter(Arc::clone(&shared_out))),
        )
        .unwrap();

        let output = String::from_utf8(lock_unpoisoned(&shared_out).clone()).unwrap();
        let responses: Vec<Value> = output
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();

        assert_eq!(responses.len(), 6);
        // id: null rejected with -32600
        assert!(responses[0]["id"].is_null());
        assert_eq!(responses[0]["error"]["code"], ERR_INVALID_REQUEST);
        // id 1: pre-init tools/list rejected with -32002
        assert_eq!(responses[1]["id"], 1);
        assert_eq!(responses[1]["error"]["code"], ERR_NOT_INITIALIZED);
        // id 2: ping always succeeds
        assert_eq!(responses[2]["id"], 2);
        assert!(responses[2]["result"].is_object());
        // id 3: initialize negotiates down 2025-03-26 -> 2024-11-05
        assert_eq!(responses[3]["id"], 3);
        assert_eq!(
            responses[3]["result"]["protocolVersion"],
            SUPPORTED_PROTOCOL_VERSION
        );
        // id 4: tools/list before notifications/initialized still rejected with -32002
        assert_eq!(responses[4]["id"], 4);
        assert_eq!(responses[4]["error"]["code"], ERR_NOT_INITIALIZED);
        // id 5: tools/list after notifications/initialized succeeds
        assert_eq!(responses[5]["id"], 5);
        assert!(responses[5]["result"]["tools"].is_array());
    }
}
