//! 本地 MCP 真实 stdio 握手自检（二进制、授权目录可读性、`initialize` + `tools/list` 10 工具与超时回收）。

use std::collections::HashSet;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::path_guard::reject_special_input_path;
use crate::tool_registry::{mcp_analysis_tools, DataAccessLevel};

use super::paths::{build_mcp_args, validate_and_canonicalize_allow_dirs};
use super::status::inspect_mcp_host_statuses;
use super::types::{McpDoctorCheck, McpDoctorReport};
use super::DEFAULT_DOCTOR_TIMEOUT_MS;

const MIN_DOCTOR_TIMEOUT_MS: u64 = 200;
const MAX_DOCTOR_TIMEOUT_MS: u64 = 60_000;
const MAX_DOCTOR_STDOUT_LINE_BYTES: usize = 1024 * 1024;
pub(super) const MAX_DOCTOR_STDERR_BYTES: usize = 8 * 1024;
const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

struct HandshakeOutcome {
    protocol_version: Option<String>,
    tool_count: usize,
    init_check: McpDoctorCheck,
    tools_check: McpDoctorCheck,
}

/// 执行本地 MCP 真实自检（二进制、目录可读性、真实 stdio `initialize` + `tools/list` 10 工具握手及 4 宿主状态）。
pub fn run_mcp_doctor(
    ottok_bin: &Path,
    allow_dirs: &[String],
    data_level: DataAccessLevel,
    home_dir: &Path,
    project_dir: Option<&Path>,
    timeout_ms: u64,
) -> McpDoctorReport {
    let expected_tools: Vec<String> = mcp_analysis_tools().into_iter().map(|t| t.name).collect();
    let expected_refs: Vec<&str> = expected_tools.iter().map(String::as_str).collect();
    let expected_tool_count = expected_refs.len();
    let host_statuses = inspect_mcp_host_statuses(home_dir, project_dir, None);

    let mut checks = Vec::with_capacity(4);
    let binary_check = check_doctor_binary(ottok_bin);
    let binary_ok = binary_check.ok;
    checks.push(binary_check);

    let (dirs_check, canonical_dirs) = check_doctor_allow_dirs(allow_dirs);
    let dirs_ok = dirs_check.ok;
    checks.push(dirs_check);

    let mut protocol_version = None;
    let mut tool_count = 0;

    if !binary_ok || !dirs_ok {
        checks.push(McpDoctorCheck {
            id: "mcp-initialize".to_string(),
            label: "MCP stdio 握手 (initialize)".to_string(),
            ok: false,
            detail: "前置二进制或授权目录校验未通过，跳过子进程握手".to_string(),
        });
        checks.push(McpDoctorCheck {
            id: "mcp-tools".to_string(),
            label: "只读分析工具清单 (tools/list)".to_string(),
            ok: false,
            detail: "前置握手未完成，跳过工具清单校验".to_string(),
        });
    } else {
        let effective_timeout_ms = if timeout_ms == 0 {
            DEFAULT_DOCTOR_TIMEOUT_MS
        } else {
            timeout_ms.clamp(MIN_DOCTOR_TIMEOUT_MS, MAX_DOCTOR_TIMEOUT_MS)
        };
        let handshake = run_stdio_handshake(
            ottok_bin,
            &canonical_dirs,
            data_level,
            &expected_refs,
            effective_timeout_ms,
        );
        protocol_version = handshake.protocol_version;
        tool_count = handshake.tool_count;
        checks.push(handshake.init_check);
        checks.push(handshake.tools_check);
    }

    let ok = checks.iter().all(|c| c.ok);
    McpDoctorReport {
        ok,
        binary_path: ottok_bin.display().to_string(),
        protocol_version,
        tool_count,
        expected_tool_count,
        checks,
        host_statuses,
    }
}

fn check_doctor_binary(ottok_bin: &Path) -> McpDoctorCheck {
    if let Err(err) = reject_special_input_path(ottok_bin) {
        return McpDoctorCheck {
            id: "binary".to_string(),
            label: "ottok 可执行文件".to_string(),
            ok: false,
            detail: err.to_string(),
        };
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match fs::metadata(ottok_bin) {
            Ok(meta) if (meta.permissions().mode() & 0o111) == 0 => {
                return McpDoctorCheck {
                    id: "binary".to_string(),
                    label: "ottok 可执行文件".to_string(),
                    ok: false,
                    detail: format!("文件 {} 缺少可执行权限（+x）", ottok_bin.display()),
                };
            }
            Err(err) => {
                return McpDoctorCheck {
                    id: "binary".to_string(),
                    label: "ottok 可执行文件".to_string(),
                    ok: false,
                    detail: format!("读取可执行文件元数据失败：{err}"),
                };
            }
            Ok(_) => {}
        }
    }

    McpDoctorCheck {
        id: "binary".to_string(),
        label: "ottok 可执行文件".to_string(),
        ok: true,
        detail: format!("已就绪：{}", ottok_bin.display()),
    }
}

fn check_doctor_allow_dirs(allow_dirs: &[String]) -> (McpDoctorCheck, Vec<PathBuf>) {
    let canonical = match validate_and_canonicalize_allow_dirs(allow_dirs) {
        Ok(dirs) => dirs,
        Err(err) => {
            return (
                McpDoctorCheck {
                    id: "allow-dirs".to_string(),
                    label: "授权目录可读性".to_string(),
                    ok: false,
                    detail: err.to_string(),
                },
                Vec::new(),
            );
        }
    };

    for dir in &canonical {
        if let Err(err) = fs::read_dir(dir) {
            return (
                McpDoctorCheck {
                    id: "allow-dirs".to_string(),
                    label: "授权目录可读性".to_string(),
                    ok: false,
                    detail: format!("目录 {} 无法读取：{err}", dir.display()),
                },
                Vec::new(),
            );
        }
    }

    (
        McpDoctorCheck {
            id: "allow-dirs".to_string(),
            label: "授权目录可读性".to_string(),
            ok: true,
            detail: format!("已校验 {} 个授权目录存在且可读", canonical.len()),
        },
        canonical,
    )
}

fn run_stdio_handshake(
    ottok_bin: &Path,
    canonical_dirs: &[PathBuf],
    data_level: DataAccessLevel,
    expected_tools: &[&str],
    timeout_ms: u64,
) -> HandshakeOutcome {
    let args = build_mcp_args(canonical_dirs, data_level);
    let mut child = match Command::new(ottok_bin)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            return failed_handshake(format!("拉起 ottok mcp 子进程失败：{err}"), None);
        }
    };

    let Some(mut stdin) = child.stdin.take() else {
        terminate_child(&mut child);
        return failed_handshake("无法获取子进程 stdin 管道".to_string(), None);
    };
    let Some(stdout) = child.stdout.take() else {
        terminate_child(&mut child);
        return failed_handshake("无法获取子进程 stdout 管道".to_string(), None);
    };
    let Some(stderr) = child.stderr.take() else {
        terminate_child(&mut child);
        return failed_handshake("无法获取子进程 stderr 管道".to_string(), None);
    };

    let stdout_rx = spawn_bounded_line_reader(stdout);
    let stderr_rx = spawn_bounded_stderr_reader(stderr);
    let deadline = Instant::now().checked_add(Duration::from_millis(timeout_ms));

    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "ottok-doctor",
                "version": env!("CARGO_PKG_VERSION")
            }
        }
    });

    if let Err(err) = write_jsonrpc_line(&mut stdin, &init_req) {
        drop(stdin);
        terminate_child(&mut child);
        return failed_handshake(
            format!("发送 initialize 请求失败：{err}"),
            collect_stderr_snippet(&stderr_rx),
        );
    }

    let init_resp = match recv_jsonrpc_response(&stdout_rx, 1, deadline) {
        Ok(val) => val,
        Err(reason) => {
            drop(stdin);
            terminate_child(&mut child);
            return failed_handshake(reason, collect_stderr_snippet(&stderr_rx));
        }
    };

    let protocol_version = match extract_protocol_version(&init_resp) {
        Ok(ver) => ver,
        Err(reason) => {
            drop(stdin);
            terminate_child(&mut child);
            return failed_handshake(reason, collect_stderr_snippet(&stderr_rx));
        }
    };

    let init_check = McpDoctorCheck {
        id: "mcp-initialize".to_string(),
        label: "MCP stdio 握手 (initialize)".to_string(),
        ok: true,
        detail: format!("握手成功，协商协议版本：{protocol_version}"),
    };

    let initialized_notif = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    let list_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    });

    if let Err(err) = write_jsonrpc_line(&mut stdin, &initialized_notif)
        .and_then(|()| write_jsonrpc_line(&mut stdin, &list_req))
    {
        drop(stdin);
        terminate_child(&mut child);
        return HandshakeOutcome {
            protocol_version: Some(protocol_version),
            tool_count: 0,
            init_check,
            tools_check: McpDoctorCheck {
                id: "mcp-tools".to_string(),
                label: "只读分析工具清单 (tools/list)".to_string(),
                ok: false,
                detail: append_stderr_detail(
                    format!("发送 tools/list 请求失败：{err}"),
                    collect_stderr_snippet(&stderr_rx),
                ),
            },
        };
    }

    drop(stdin);

    let list_resp = match recv_jsonrpc_response(&stdout_rx, 2, deadline) {
        Ok(val) => val,
        Err(reason) => {
            terminate_child(&mut child);
            return HandshakeOutcome {
                protocol_version: Some(protocol_version),
                tool_count: 0,
                init_check,
                tools_check: McpDoctorCheck {
                    id: "mcp-tools".to_string(),
                    label: "只读分析工具清单 (tools/list)".to_string(),
                    ok: false,
                    detail: append_stderr_detail(reason, collect_stderr_snippet(&stderr_rx)),
                },
            };
        }
    };

    wait_or_terminate_child(&mut child, Duration::from_millis(300));
    let (tool_count, tools_check) = evaluate_tools_list_response(&list_resp, expected_tools);

    HandshakeOutcome {
        protocol_version: Some(protocol_version),
        tool_count,
        init_check,
        tools_check,
    }
}

fn failed_handshake(reason: String, stderr: Option<String>) -> HandshakeOutcome {
    HandshakeOutcome {
        protocol_version: None,
        tool_count: 0,
        init_check: McpDoctorCheck {
            id: "mcp-initialize".to_string(),
            label: "MCP stdio 握手 (initialize)".to_string(),
            ok: false,
            detail: append_stderr_detail(reason, stderr),
        },
        tools_check: McpDoctorCheck {
            id: "mcp-tools".to_string(),
            label: "只读分析工具清单 (tools/list)".to_string(),
            ok: false,
            detail: "initialize 握手失败，未执行工具清单校验".to_string(),
        },
    }
}

fn append_stderr_detail(base: String, stderr: Option<String>) -> String {
    match stderr {
        Some(msg) if !msg.is_empty() => format!("{base}（stderr: {msg}）"),
        _ => base,
    }
}

fn write_jsonrpc_line(stdin: &mut impl Write, payload: &Value) -> io::Result<()> {
    let serialized = serde_json::to_string(payload)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
    stdin.write_all(serialized.as_bytes())?;
    stdin.write_all(b"\n")?;
    stdin.flush()
}

fn spawn_bounded_line_reader(
    stdout: impl Read + Send + 'static,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::sync_channel(16);
    let _ = thread::Builder::new()
        .name("ottok-doctor-stdout".to_string())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            for _ in 0..32 {
                let mut buf = Vec::new();
                match read_bounded_line(&mut reader, MAX_DOCTOR_STDOUT_LINE_BYTES, &mut buf) {
                    Ok(0) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf).trim().to_string();
                        if tx.send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err));
                        break;
                    }
                }
            }
        });
    rx
}

fn read_bounded_line(
    reader: &mut impl BufRead,
    max_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<usize, String> {
    out.clear();
    let mut total = 0usize;
    loop {
        let available = reader
            .fill_buf()
            .map_err(|err| format!("读取子进程 stdout 失败：{err}"))?;
        if available.is_empty() {
            return Ok(total);
        }
        let newline_pos = available.iter().position(|&b| b == b'\n');
        let take_len = newline_pos.map_or(available.len(), |idx| idx + 1);
        if total + take_len > max_bytes {
            return Err("子进程 stdout 单行响应超过 1 MiB 安全上限".to_string());
        }
        out.extend_from_slice(&available[..take_len]);
        total += take_len;
        reader.consume(take_len);
        if newline_pos.is_some() {
            return Ok(total);
        }
    }
}

pub(super) fn spawn_bounded_stderr_reader(
    mut stderr: impl Read + Send + 'static,
) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = thread::Builder::new()
        .name("ottok-doctor-stderr".to_string())
        .spawn(move || {
            let mut captured = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if captured.len() < MAX_DOCTOR_STDERR_BYTES {
                            let remain = MAX_DOCTOR_STDERR_BYTES - captured.len();
                            captured.extend_from_slice(&chunk[..n.min(remain)]);
                        }
                    }
                }
            }
            let text = String::from_utf8_lossy(&captured).trim().to_string();
            let _ = tx.send(text);
        });
    rx
}

fn collect_stderr_snippet(rx: &mpsc::Receiver<String>) -> Option<String> {
    rx.recv_timeout(Duration::from_millis(120))
        .ok()
        .filter(|s| !s.is_empty())
        .map(|s| {
            let single_line = s.lines().collect::<Vec<_>>().join(" | ");
            if single_line.chars().count() > 240 {
                let truncated: String = single_line.chars().take(240).collect();
                format!("{truncated}...")
            } else {
                single_line
            }
        })
}

fn recv_jsonrpc_response(
    rx: &mpsc::Receiver<Result<String, String>>,
    expected_id: u64,
    deadline: Option<Instant>,
) -> Result<Value, String> {
    for _ in 0..16 {
        let wait = match deadline {
            Some(limit) => {
                let now = Instant::now();
                if now >= limit {
                    return Err("等待 MCP 子进程响应超时，已强制终止子进程".to_string());
                }
                limit.saturating_duration_since(now)
            }
            None => Duration::from_millis(DEFAULT_DOCTOR_TIMEOUT_MS),
        };
        let raw_line = match rx.recv_timeout(wait) {
            Ok(Ok(line)) => line,
            Ok(Err(err)) => return Err(err),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err("等待 MCP 子进程响应超时，已强制终止子进程".to_string());
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("MCP 子进程在返回 JSON-RPC 响应前已退出".to_string());
            }
        };
        if raw_line.is_empty() {
            continue;
        }
        let parsed: Value = serde_json::from_str(&raw_line).map_err(|err| {
            format!("MCP 子进程返回了非 JSON-RPC 内容（可能存在 stdout 污染）：{err}")
        })?;
        if parsed.get("id").and_then(Value::as_u64) == Some(expected_id) {
            return Ok(parsed);
        }
    }
    Err(format!(
        "未在预期消息数内收到 id={expected_id} 的 JSON-RPC 响应"
    ))
}

fn extract_protocol_version(resp: &Value) -> Result<String, String> {
    if let Some(err_obj) = resp.get("error") {
        return Err(format!("initialize 返回 JSON-RPC 错误：{err_obj}"));
    }
    let version = resp
        .get("result")
        .and_then(|r| r.get("protocolVersion"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "initialize 响应缺少有效的 result.protocolVersion 字段".to_string())?;
    Ok(version.to_string())
}

fn evaluate_tools_list_response(resp: &Value, expected_tools: &[&str]) -> (usize, McpDoctorCheck) {
    if let Some(err_obj) = resp.get("error") {
        return (
            0,
            McpDoctorCheck {
                id: "mcp-tools".to_string(),
                label: "只读分析工具清单 (tools/list)".to_string(),
                ok: false,
                detail: format!("tools/list 返回 JSON-RPC 错误：{err_obj}"),
            },
        );
    }

    let Some(tools) = resp
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(Value::as_array)
    else {
        return (
            0,
            McpDoctorCheck {
                id: "mcp-tools".to_string(),
                label: "只读分析工具清单 (tools/list)".to_string(),
                ok: false,
                detail: "tools/list 响应缺少 result.tools 数组".to_string(),
            },
        );
    };

    let actual_names: Vec<String> = tools
        .iter()
        .filter_map(|item| {
            item.get("name")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .collect();
    let actual_set: HashSet<&str> = actual_names.iter().map(String::as_str).collect();
    let expected_set: HashSet<&str> = expected_tools.iter().copied().collect();

    let missing: Vec<&str> = expected_tools
        .iter()
        .copied()
        .filter(|name| !actual_set.contains(name))
        .collect();
    let unexpected: Vec<&str> = actual_names
        .iter()
        .map(String::as_str)
        .filter(|name| !expected_set.contains(name))
        .collect();

    let count = actual_names.len();
    if missing.is_empty() && unexpected.is_empty() && count == expected_tools.len() {
        return (
            count,
            McpDoctorCheck {
                id: "mcp-tools".to_string(),
                label: "只读分析工具清单 (tools/list)".to_string(),
                ok: true,
                detail: format!(
                    "已校验 {count}/{} 个只读分析工具全部就绪",
                    expected_tools.len()
                ),
            },
        );
    }

    let mut parts = Vec::new();
    if !missing.is_empty() {
        parts.push(format!("缺失：{}", missing.join(", ")));
    }
    if !unexpected.is_empty() {
        parts.push(format!("多余：{}", unexpected.join(", ")));
    }
    if parts.is_empty() {
        parts.push(format!("存在重复工具名（共返回 {count} 项）"));
    }

    (
        count,
        McpDoctorCheck {
            id: "mcp-tools".to_string(),
            label: "只读分析工具清单 (tools/list)".to_string(),
            ok: false,
            detail: format!(
                "工具清单不匹配（{count}/{}）：{}",
                expected_tools.len(),
                parts.join("；")
            ),
        },
    )
}

fn wait_or_terminate_child(child: &mut Child, grace: Duration) {
    let deadline = Instant::now().checked_add(grace);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => {
                if deadline.is_some_and(|d| Instant::now() >= d) {
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(_) => break,
        }
    }
    terminate_child(child);
}

fn terminate_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}
