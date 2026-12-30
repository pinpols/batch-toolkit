use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::tempdir;

fn ottok_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ottok")
}

struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl McpClient {
    fn spawn(args: &[&str]) -> Self {
        let mut child = Command::new(ottok_bin())
            .arg("mcp")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn ottok mcp");
        let stdin = child.stdin.take().expect("take stdin");
        let stdout = BufReader::new(child.stdout.take().expect("take stdout"));
        Self {
            child,
            stdin: Some(stdin),
            stdout,
        }
    }

    fn send(&mut self, msg: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        let line = serde_json::to_string(msg).expect("serialize msg");
        writeln!(stdin, "{line}").expect("write json-rpc line");
        stdin.flush().expect("flush stdin");
    }

    fn send_raw_line(&mut self, raw: &str) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        writeln!(stdin, "{raw}").expect("write raw line");
        stdin.flush().expect("flush stdin");
    }

    fn read_msg(&mut self) -> Value {
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).expect("read stdout line");
        assert!(n > 0, "unexpected EOF while waiting for MCP response");
        serde_json::from_str(line.trim()).expect("parse JSON-RPC message")
    }

    fn read_raw_response_for_id(&mut self, expected_id: i64) -> (String, Value) {
        loop {
            let mut line = String::new();
            let n = self.stdout.read_line(&mut line).expect("read stdout line");
            assert!(n > 0, "unexpected EOF while waiting for MCP response");
            let msg: Value = serde_json::from_str(line.trim()).expect("parse JSON-RPC message");
            if msg.get("id").and_then(Value::as_i64) == Some(expected_id) {
                return (line, msg);
            }
            if msg.get("method").is_some() && msg.get("id").is_none() {
                continue;
            }
            panic!("收到非预期 ID 的响应: expected={expected_id}, actual={msg}");
        }
    }

    /// 读取下一条匹配 `id` 的响应（跳过中间可能出现的 `notifications/progress`）。
    fn read_response_for_id(&mut self, expected_id: i64) -> Value {
        loop {
            let msg = self.read_msg();
            if msg.get("id").and_then(Value::as_i64) == Some(expected_id) {
                return msg;
            }
            if msg.get("method").is_some() && msg.get("id").is_none() {
                // 忽略服务端推送的通知（如 notifications/progress）
                continue;
            }
            panic!("收到非预期 ID 的响应: expected={expected_id}, actual={msg}");
        }
    }

    fn initialize(&mut self, protocol_version: &str) -> Value {
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": protocol_version,
                "capabilities": {},
                "clientInfo": { "name": "mcp-e2e", "version": "1.0.0" }
            }
        }));
        let resp = self.read_response_for_id(1);
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));
        resp
    }

    fn call_tool(&mut self, id: i64, name: &str, arguments: Value) -> (bool, Value) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments
            }
        }));
        let resp = self.read_response_for_id(id);
        assert!(
            resp.get("error").is_none(),
            "tools/call 返回了意外协议错误: {resp}"
        );
        let result = &resp["result"];
        let is_error = result["isError"].as_bool().expect("isError bool");
        let text = result["content"][0]["text"]
            .as_str()
            .expect("content[0].text string");
        let parsed: Value = serde_json::from_str(text).expect("tool output must be valid JSON");
        (is_error, parsed)
    }

    fn close_stdin(&mut self) {
        self.stdin.take();
    }

    fn wait_exit(mut self, timeout: Duration) -> std::process::ExitStatus {
        self.close_stdin();
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                return status;
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                panic!("ottok mcp 未在 {:?} 内完成 EOF 优雅退出", timeout);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn generate_chk_for(file: &Path) {
    let out = Command::new(ottok_bin())
        .args(["chk-gen", file.to_str().unwrap()])
        .output()
        .expect("run chk-gen");
    assert!(
        out.status.success(),
        "chk-gen failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn startup_refuses_without_allow_dir_or_unrestricted() {
    let out = Command::new(ottok_bin())
        .args(["mcp"])
        .output()
        .expect("run ottok mcp without flags");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        out.stdout.is_empty(),
        "startup refusal must not write to stdout"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--allow-dir") && stderr.contains("--unrestricted-paths"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn lifecycle_version_negotiation_pre_init_rejection_ping_and_exact_ten_tools() {
    let dir = tempdir().unwrap();
    let allow = dir.path().to_str().unwrap();

    // 1. Pre-init rejection + ping + 2024-11-05 negotiation + exact 10 tools
    let mut client = McpClient::spawn(&["--allow-dir", allow]);

    client.send(&json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/list" }));
    let pre_list = client.read_response_for_id(10);
    assert_eq!(pre_list["error"]["code"], -32002);

    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/call",
        "params": { "name": "ottok_sniff", "arguments": { "path": "a.csv" } }
    }));
    let pre_call = client.read_response_for_id(11);
    assert_eq!(pre_call["error"]["code"], -32002);

    client.send(&json!({ "jsonrpc": "2.0", "id": 12, "method": "ping" }));
    let ping_resp = client.read_response_for_id(12);
    assert!(ping_resp["result"].is_object());

    let init_resp = client.initialize("2024-11-05");
    assert_eq!(init_resp["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "ottok-mcp");

    client.send(&json!({ "jsonrpc": "2.0", "id": 13, "method": "tools/list" }));
    let list_resp = client.read_response_for_id(13);
    let tools = list_resp["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), 10);

    let names: HashSet<&str> = tools
        .iter()
        .map(|t| t["name"].as_str().expect("tool name"))
        .collect();
    let expected: HashSet<&str> = [
        "ottok_sniff",
        "ottok_inspect",
        "ottok_inspect_dir",
        "ottok_profile",
        "ottok_preview",
        "ottok_search",
        "ottok_chk_verify",
        "ottok_chk_verify_dir",
        "ottok_reconcile",
        "ottok_log_analyze",
    ]
    .into_iter()
    .collect();
    assert_eq!(names, expected);

    // Confirm mutating tools are rejected
    for (index, forbidden) in ["ottok_clean", "ottok_mask", "ottok_recipe_run"]
        .into_iter()
        .enumerate()
    {
        let (is_err, payload) =
            client.call_tool(14 + index as i64, forbidden, json!({ "path": "x.csv" }));
        assert!(is_err, "{forbidden} must fail");
        assert_eq!(payload["errorCode"], "UNKNOWN_TOOL");
    }

    let status = client.wait_exit(Duration::from_secs(5));
    assert!(status.success());

    // 2. Newer version 2025-03-26 gracefully negotiates down to 2024-11-05
    let mut client2 = McpClient::spawn(&["--allow-dir", allow]);
    let init2 = client2.initialize("2025-03-26");
    assert_eq!(init2["result"]["protocolVersion"], "2024-11-05");
    assert!(client2.wait_exit(Duration::from_secs(5)).success());
}

#[test]
fn all_ten_tools_execute_and_forbid_export_arguments() {
    let dir = tempdir().unwrap();
    let allow = dir.path();

    let left_csv = allow.join("orders_left.csv");
    let right_csv = allow.join("orders_right.csv");
    let log_file = allow.join("service.log");

    fs::write(
        &left_csv,
        "id,name,phone,amount,note\n\
         1,Alice,13812345678,100.50,ok\n\
         2,Bob,13912345678,200.00,ok\n\
         3,Charlie,13712345678,300.00,ok\n\
         4,David,13612345678,400.00,ok\n\
         5,Eva,13512345678,500.00,ok\n\
         6,Frank,13412345678,600.00,ok,EXTRA_COL\n",
    )
    .unwrap();
    fs::write(
        &right_csv,
        "id,name,phone,amount,note\n\
         1,Alice,13812345678,100.50,ok\n\
         2,Bob,13912345678,250.00,changed\n\
         7,Grace,13312345678,700.00,only_right\n",
    )
    .unwrap();
    fs::write(
        &log_file,
        "2026-12-29 10:00:01 INFO [main] service started\n\
         2026-12-29 10:01:02 ERROR [w1] auth failed Bearer secret_token_1234567890 phone=13812345678\n\
         java.lang.IllegalStateException: boom\n    at Service.run(Service.java:42)\n",
    )
    .unwrap();

    generate_chk_for(&left_csv);
    generate_chk_for(&right_csv);
    generate_chk_for(&log_file);

    let mut client = McpClient::spawn(&["--allow-dir", allow.to_str().unwrap()]);
    client.initialize("2024-11-05");

    // 1. ottok_sniff
    let (is_err, res) = client.call_tool(
        101,
        "ottok_sniff",
        json!({ "path": left_csv.to_str().unwrap() }),
    );
    assert!(!is_err, "ottok_sniff failed: {res}");
    assert_eq!(res["tool"], "ottok_sniff");
    assert_eq!(res["data"]["suggestedDelimiter"], ",");
    assert_eq!(res["data"]["fileName"], "orders_left.csv");

    // 2. ottok_inspect
    let (is_err, res) = client.call_tool(
        102,
        "ottok_inspect",
        json!({ "path": left_csv.to_str().unwrap(), "delimiter": "," }),
    );
    assert!(!is_err, "ottok_inspect failed: {res}");
    assert_eq!(res["data"]["lineCount"], 7);
    assert_eq!(res["data"]["healthy"], false);
    assert!(res["data"]["sha256"].as_str().unwrap().len() == 64);

    // 3. ottok_inspect_dir
    let (is_err, res) = client.call_tool(
        103,
        "ottok_inspect_dir",
        json!({ "path": allow.to_str().unwrap(), "maxFiles": 10 }),
    );
    assert!(!is_err, "ottok_inspect_dir failed: {res}");
    assert!(res["data"]["totalFiles"].as_u64().unwrap() >= 3);
    // Ensure directory path is stripped to basename (no absolute dir prefix)
    assert!(!res["data"]["directory"].as_str().unwrap().contains('/'));

    // 4. ottok_profile（含第 6 行多出 1 列，动态扩展为 6 列，且 phone 列敏感数值统计被抑制）
    let (is_err, res) = client.call_tool(
        104,
        "ottok_profile",
        json!({ "path": left_csv.to_str().unwrap(), "delimiter": ",", "topK": 3 }),
    );
    assert!(!is_err, "ottok_profile failed: {res}");
    assert_eq!(res["data"]["columnCount"], 6);
    let cols = res["data"]["columns"].as_array().unwrap();
    assert_eq!(cols[2]["name"], "phone");
    assert!(cols[2]["numericMin"].is_null());
    assert!(cols[2]["numericMax"].is_null());
    assert!(cols[2]["numericSum"].is_null());

    // 5. ottok_preview (head + tail)
    let (is_err, res) = client.call_tool(
        105,
        "ottok_preview",
        json!({ "path": left_csv.to_str().unwrap(), "mode": "head", "startLine": 1, "limit": 3, "delimiter": "," }),
    );
    assert!(!is_err, "ottok_preview head failed: {res}");
    assert_eq!(res["data"]["lines"].as_array().unwrap().len(), 3);

    let (is_err, res_tail) = client.call_tool(
        106,
        "ottok_preview",
        json!({ "path": left_csv.to_str().unwrap(), "mode": "tail", "limit": 2, "delimiter": "," }),
    );
    assert!(!is_err, "ottok_preview tail failed: {res_tail}");
    assert_eq!(res_tail["data"]["lines"].as_array().unwrap().len(), 2);

    // 6. ottok_search + verify exportPath is rejected
    let (is_err, res) = client.call_tool(
        107,
        "ottok_search",
        json!({ "path": left_csv.to_str().unwrap(), "query": "Alice" }),
    );
    assert!(!is_err, "ottok_search failed: {res}");
    assert_eq!(res["data"]["totalMatches"], 1);
    assert!(res["data"]["exportedPath"].is_null());

    let forbidden_export = allow.join("must_not_exist_search.csv");
    let (is_err, res_forbid) = client.call_tool(
        108,
        "ottok_search",
        json!({
            "path": left_csv.to_str().unwrap(),
            "query": "Alice",
            "exportPath": forbidden_export.to_str().unwrap()
        }),
    );
    assert!(is_err, "exportPath must be rejected");
    assert_eq!(res_forbid["errorCode"], "INVALID_ARGUMENTS");
    assert!(!forbidden_export.exists());

    // 7. ottok_chk_verify
    let (is_err, res) = client.call_tool(
        109,
        "ottok_chk_verify",
        json!({ "path": left_csv.to_str().unwrap() }),
    );
    assert!(!is_err, "ottok_chk_verify failed: {res}");
    assert_eq!(res["data"]["valid"], true);

    // 8. ottok_chk_verify_dir
    let (is_err, res) = client.call_tool(
        110,
        "ottok_chk_verify_dir",
        json!({ "path": allow.to_str().unwrap() }),
    );
    assert!(!is_err, "ottok_chk_verify_dir failed: {res}");
    assert_eq!(res["data"]["allVerified"], true);

    // 9. ottok_reconcile + verify exportDiffPath is rejected
    let (is_err, res) = client.call_tool(
        111,
        "ottok_reconcile",
        json!({
            "leftPath": left_csv.to_str().unwrap(),
            "rightPath": right_csv.to_str().unwrap(),
            "keyColumn": 0,
            "skipHeader": true
        }),
    );
    assert!(!is_err, "ottok_reconcile failed: {res}");
    assert_eq!(res["data"]["matchedCount"], 1);
    assert_eq!(res["data"]["mismatchCount"], 1);
    assert!(res["data"]["exportedPath"].is_null());

    let forbidden_diff = allow.join("must_not_exist_diff.csv");
    let (is_err, res_forbid_diff) = client.call_tool(
        112,
        "ottok_reconcile",
        json!({
            "leftPath": left_csv.to_str().unwrap(),
            "rightPath": right_csv.to_str().unwrap(),
            "exportDiffPath": forbidden_diff.to_str().unwrap()
        }),
    );
    assert!(is_err, "exportDiffPath must be rejected");
    assert_eq!(res_forbid_diff["errorCode"], "INVALID_ARGUMENTS");
    assert!(!forbidden_diff.exists());

    // 10. ottok_log_analyze
    let (is_err, res) = client.call_tool(
        113,
        "ottok_log_analyze",
        json!({ "path": log_file.to_str().unwrap(), "topN": 5 }),
    );
    assert!(!is_err, "ottok_log_analyze failed: {res}");
    assert_eq!(res["data"]["errorEvents"], 1);
    let log_str = serde_json::to_string(&res).unwrap();
    assert!(!log_str.contains("secret_token_1234567890"));
    assert!(!log_str.contains("13812345678"));

    assert!(client.wait_exit(Duration::from_secs(5)).success());
}

#[test]
fn path_jail_blocks_traversal_prefix_trick_symlinks_chk_escape_and_fifo() {
    let root = tempdir().unwrap();
    let allow_dir = root.path().join("allow");
    let sibling_secret_dir = root.path().join("allow_secret");
    fs::create_dir_all(&allow_dir).unwrap();
    fs::create_dir_all(&sibling_secret_dir).unwrap();

    let allowed_file = allow_dir.join("ok.csv");
    let secret_file = sibling_secret_dir.join("secret.csv");
    fs::write(&allowed_file, "a,b\n1,2\n").unwrap();
    fs::write(&secret_file, "secret,val\ntop,999\n").unwrap();
    generate_chk_for(&secret_file);

    let mut client = McpClient::spawn(&["--allow-dir", allow_dir.to_str().unwrap()]);
    client.initialize("2024-11-05");

    // 1. .. traversal
    let traversal = format!("{}/../allow_secret/secret.csv", allow_dir.display());
    let (is_err, res) = client.call_tool(201, "ottok_preview", json!({ "path": traversal }));
    assert!(is_err, ".. traversal must be blocked: {res}");
    assert_eq!(res["errorCode"], "PATH_DENIED");

    // 2. Prefix trick (/allow_secret starts with string "/allow")
    let (is_err, res) = client.call_tool(
        202,
        "ottok_inspect",
        json!({ "path": secret_file.to_str().unwrap() }),
    );
    assert!(is_err, "prefix trick must be blocked: {res}");
    assert_eq!(res["errorCode"], "PATH_DENIED");

    // 3. Explicit chkPath escape
    let secret_chk = sibling_secret_dir.join("secret.csv.chk");
    let (is_err, res) = client.call_tool(
        203,
        "ottok_chk_verify",
        json!({
            "path": allowed_file.to_str().unwrap(),
            "chkPath": secret_chk.to_str().unwrap()
        }),
    );
    assert!(is_err, "explicit chkPath escape must be blocked: {res}");
    assert_eq!(res["errorCode"], "PATH_DENIED");

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        // 4. Symlink escaping --allow-dir
        let escape_link = allow_dir.join("escape_link.csv");
        symlink(&secret_file, &escape_link).unwrap();
        let (is_err, res) = client.call_tool(
            204,
            "ottok_preview",
            json!({ "path": escape_link.to_str().unwrap() }),
        );
        assert!(is_err, "symlink escape must be blocked: {res}");
        assert_eq!(res["errorCode"], "PATH_DENIED");

        // 5. Implicit paired .chk symlink escaping --allow-dir
        let paired_chk_escape = allow_dir.join("ok.csv.chk");
        symlink(&secret_chk, &paired_chk_escape).unwrap();
        let (is_err, res) = client.call_tool(
            205,
            "ottok_chk_verify",
            json!({ "path": allowed_file.to_str().unwrap() }),
        );
        assert!(is_err, "paired .chk symlink escape must be blocked: {res}");
        assert_eq!(res["errorCode"], "PATH_DENIED");

        // 5b. Valid internal symlink inside --allow-dir with paired alias .chk must succeed
        let real_subdir = allow_dir.join("real");
        let link_subdir = allow_dir.join("links");
        fs::create_dir_all(&real_subdir).unwrap();
        fs::create_dir_all(&link_subdir).unwrap();
        let real_csv = real_subdir.join("real.csv");
        fs::write(&real_csv, "k,v\n1,ok\n").unwrap();
        generate_chk_for(&real_csv);
        let real_chk = real_subdir.join("real.csv.chk");
        let alias_csv = link_subdir.join("alias.csv");
        let alias_chk = link_subdir.join("alias.csv.chk");
        symlink(&real_csv, &alias_csv).unwrap();
        fs::rename(&real_chk, &alias_chk).unwrap();
        let (is_err, res) = client.call_tool(
            2055,
            "ottok_chk_verify",
            json!({ "path": alias_csv.to_str().unwrap() }),
        );
        assert!(
            !is_err && res["data"]["valid"] == true,
            "valid internal symlink with paired alias .chk must pass: {res}"
        );

        // 6. Unix FIFO special file must be rejected immediately without blocking!
        let fifo_path = allow_dir.join("blocking.fifo");
        let mkfifo_status = Command::new("mkfifo")
            .arg(&fifo_path)
            .status()
            .expect("run mkfifo");
        assert!(mkfifo_status.success(), "mkfifo failed");

        let started = Instant::now();
        let (is_err, res) = client.call_tool(
            206,
            "ottok_inspect",
            json!({ "path": fifo_path.to_str().unwrap() }),
        );
        let elapsed = started.elapsed();
        assert!(is_err, "FIFO must be rejected: {res}");
        assert!(
            elapsed < Duration::from_secs(2),
            "FIFO rejection must be immediate and non-blocking, took {:?}",
            elapsed
        );
        assert!(
            res["errorCode"] == "SPECIAL_FILE_REJECTED" || res["errorCode"] == "PATH_DENIED",
            "unexpected FIFO errorCode: {res}"
        );
    }

    assert!(client.wait_exit(Duration::from_secs(5)).success());
}

#[test]
fn data_level_enforces_metadata_masked_and_raw_secret_redaction() {
    let dir = tempdir().unwrap();
    let allow = dir.path();

    let sensitive_csv = allow.join("sensitive.csv");
    fs::write(
        &sensitive_csv,
        "name,phone,id_no,bank_card,email,auth_note\n\
         ZhangSan,13812345678,110101199001011234,6222021234567890,alice@example.com,Bearer super_secret_token_987654321 sk-live-secret9876543210\n\
         LiSi,13987654321,110101199002022345,6222029876543210,bob@example.com,normal_row,EXTRA\n",
    )
    .unwrap();

    let header_mask_csv = allow.join("header_mask.csv");
    fs::write(
        &header_mask_csv,
        "id,姓名,cust_name,acct_no,note\n\
         1,张三丰,AliceSmith,ACC998877,{\"password\": \"SuperSecretJson99\", \"api_key\": \"MySecretKey88\"}\n\
         2,李四光,BobJones,ACC112233,{\"client_secret\":\"TopSecret77\"}\n",
    )
    .unwrap();

    // 1. Metadata mode: zero samples/snippets/topValues
    let mut meta_client = McpClient::spawn(&[
        "--allow-dir",
        allow.to_str().unwrap(),
        "--data-level",
        "metadata",
    ]);
    meta_client.initialize("2024-11-05");

    let (is_err, prev_meta) = meta_client.call_tool(
        301,
        "ottok_preview",
        json!({ "path": sensitive_csv.to_str().unwrap(), "delimiter": "," }),
    );
    assert!(!is_err);
    assert!(
        prev_meta["data"]["lines"].as_array().unwrap().is_empty(),
        "metadata preview must return zero lines: {prev_meta}"
    );
    let prev_meta_str = serde_json::to_string(&prev_meta).unwrap();
    for forbidden in [
        "13812345678",
        "110101199001011234",
        "6222021234567890",
        "alice@example.com",
        "super_secret_token_987654321",
        "sk-live-secret9876543210",
    ] {
        assert!(!prev_meta_str.contains(forbidden));
    }

    let (is_err, insp_meta) = meta_client.call_tool(
        302,
        "ottok_inspect",
        json!({ "path": sensitive_csv.to_str().unwrap(), "delimiter": "," }),
    );
    assert!(!is_err);
    assert!(insp_meta["data"]["issues"].as_array().unwrap().is_empty());
    assert_eq!(insp_meta["data"]["formatMismatchLines"], 1);

    let (is_err, search_meta) = meta_client.call_tool(
        303,
        "ottok_search",
        json!({ "path": sensitive_csv.to_str().unwrap(), "query": "ZhangSan" }),
    );
    assert!(!is_err);
    assert_eq!(search_meta["data"]["totalMatches"], 1);
    assert!(
        search_meta["data"]["matches"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(meta_client.wait_exit(Duration::from_secs(5)).success());

    // 2. Masked mode (default): PII AND secrets redacted
    let mut masked_client = McpClient::spawn(&["--allow-dir", allow.to_str().unwrap()]);
    masked_client.initialize("2024-11-05");

    let (is_err, prev_masked) = masked_client.call_tool(
        311,
        "ottok_preview",
        json!({ "path": sensitive_csv.to_str().unwrap(), "delimiter": "," }),
    );
    assert!(!is_err);
    assert_eq!(prev_masked["data"]["lines"].as_array().unwrap().len(), 3);
    assert!(prev_masked["redactionCount"].as_u64().unwrap() > 0);
    let prev_masked_str = serde_json::to_string(&prev_masked).unwrap();
    for forbidden in [
        "13812345678",
        "110101199001011234",
        "6222021234567890",
        "alice@example.com",
        "super_secret_token_987654321",
        "sk-live-secret9876543210",
    ] {
        assert!(
            !prev_masked_str.contains(forbidden),
            "masked mode leaked '{forbidden}' in {prev_masked_str}"
        );
    }

    // Masked mode with startLine > 1 AND mode == "tail" must still apply header-aware column masking
    let (is_err, prev_offset) = masked_client.call_tool(
        312,
        "ottok_preview",
        json!({
            "path": header_mask_csv.to_str().unwrap(),
            "mode": "head",
            "startLine": 2,
            "limit": 5,
            "delimiter": ",",
            "hasHeader": true
        }),
    );
    assert!(!is_err, "masked startLine=2 preview failed: {prev_offset}");
    let prev_offset_str = serde_json::to_string(&prev_offset).unwrap();
    for forbidden in [
        "张三丰",
        "AliceSmith",
        "ACC998877",
        "李四光",
        "BobJones",
        "ACC112233",
        "SuperSecretJson99",
        "MySecretKey88",
        "TopSecret77",
    ] {
        assert!(
            !prev_offset_str.contains(forbidden),
            "masked startLine=2 leaked '{forbidden}' in {prev_offset_str}"
        );
    }

    let (is_err, prev_tail) = masked_client.call_tool(
        313,
        "ottok_preview",
        json!({
            "path": header_mask_csv.to_str().unwrap(),
            "mode": "tail",
            "limit": 2,
            "delimiter": ",",
            "hasHeader": true
        }),
    );
    assert!(!is_err, "masked tail preview failed: {prev_tail}");
    let prev_tail_str = serde_json::to_string(&prev_tail).unwrap();
    for forbidden in [
        "张三丰",
        "AliceSmith",
        "ACC998877",
        "李四光",
        "BobJones",
        "ACC112233",
        "SuperSecretJson99",
        "MySecretKey88",
        "TopSecret77",
    ] {
        assert!(
            !prev_tail_str.contains(forbidden),
            "masked tail leaked '{forbidden}' in {prev_tail_str}"
        );
    }
    assert!(masked_client.wait_exit(Duration::from_secs(5)).success());

    // 3. Raw mode: raw PII allowed, BUT Bearer & sk- secrets MUST STILL BE REDACTED
    let mut raw_client = McpClient::spawn(&[
        "--allow-dir",
        allow.to_str().unwrap(),
        "--data-level",
        "raw",
    ]);
    raw_client.initialize("2024-11-05");

    let (is_err, prev_raw) = raw_client.call_tool(
        321,
        "ottok_preview",
        json!({ "path": sensitive_csv.to_str().unwrap(), "delimiter": "," }),
    );
    assert!(!is_err);
    let prev_raw_str = serde_json::to_string(&prev_raw).unwrap();
    assert!(
        prev_raw_str.contains("13812345678"),
        "raw mode should allow raw non-secret data"
    );
    assert!(
        prev_raw_str.contains("alice@example.com"),
        "raw mode should allow raw email"
    );
    assert!(
        !prev_raw_str.contains("super_secret_token_987654321"),
        "raw mode MUST STILL redact Bearer secret!"
    );
    assert!(
        !prev_raw_str.contains("sk-live-secret9876543210"),
        "raw mode MUST STILL redact sk- secret!"
    );

    // Raw mode MUST STILL redact JSON-quoted secrets
    let (is_err, prev_raw_json) = raw_client.call_tool(
        322,
        "ottok_preview",
        json!({ "path": header_mask_csv.to_str().unwrap(), "delimiter": "," }),
    );
    assert!(!is_err);
    let prev_raw_json_str = serde_json::to_string(&prev_raw_json).unwrap();
    assert!(
        prev_raw_json_str.contains("张三丰"),
        "raw mode allows non-secret business fields"
    );
    for secret in ["SuperSecretJson99", "MySecretKey88", "TopSecret77"] {
        assert!(
            !prev_raw_json_str.contains(secret),
            "raw mode MUST STILL redact JSON-quoted secret '{secret}' in {prev_raw_json_str}"
        );
    }
    assert!(raw_client.wait_exit(Duration::from_secs(5)).success());
}

#[test]
fn budgets_enforce_response_cap_input_frame_limit_and_session_quota() {
    let dir = tempdir().unwrap();
    let allow = dir.path();

    // Oversized single line (200 KiB)
    let huge_line_file = allow.join("huge_line.txt");
    let huge_line = format!("prefix,{}\nsecond_line\n", "A".repeat(200 * 1024));
    fs::write(&huge_line_file, huge_line).unwrap();

    // 1. Per-response budget cap & oversized stdin input frame rejection
    let mut client = McpClient::spawn(&[
        "--allow-dir",
        allow.to_str().unwrap(),
        "--max-response-bytes",
        "2048",
        "--max-input-bytes",
        "512",
    ]);
    client.initialize("2024-11-05");

    // Preview oversized line -> valid JSON, <= 2048 bytes, marked truncated
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 401,
        "method": "tools/call",
        "params": {
            "name": "ottok_preview",
            "arguments": { "path": huge_line_file.to_str().unwrap(), "limit": 5 }
        }
    }));
    let resp = client.read_response_for_id(401);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.len() <= 2048,
        "response text length {} exceeded max_response_bytes 2048",
        text.len()
    );
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed["budget"]["truncated"], true);

    // Oversized stdin JSON-RPC frame (> 512 bytes) -> rejected with -32600, server stays alive
    let oversized_frame = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":402,\"method\":\"ping\",\"params\":{{\"pad\":\"{}\"}}}}",
        "Z".repeat(2048)
    );
    client.send_raw_line(&oversized_frame);
    let err_msg = client.read_msg();
    assert_eq!(err_msg["error"]["code"], -32600);

    // Server must still respond to ping after rejecting oversized frame
    client.send(&json!({ "jsonrpc": "2.0", "id": 403, "method": "ping" }));
    let ping_after = client.read_response_for_id(403);
    assert!(ping_after["result"].is_object());
    assert!(client.wait_exit(Duration::from_secs(5)).success());

    // 2. Session byte quota enforcement
    let small_file = allow.join("quota.csv");
    fs::write(&small_file, "a,b,c\n1,2,3\n4,5,6\n").unwrap();
    let mut quota_client = McpClient::spawn(&[
        "--allow-dir",
        allow.to_str().unwrap(),
        "--max-session-bytes",
        "900",
    ]);
    quota_client.initialize("2024-11-05");

    let (is_err1, _) = quota_client.call_tool(
        410,
        "ottok_sniff",
        json!({ "path": small_file.to_str().unwrap() }),
    );
    assert!(!is_err1, "first call within quota should succeed");

    // Repeated calls must hit SESSION_BUDGET_EXCEEDED
    let mut hit_quota = false;
    for id in 411..420 {
        let (is_err, payload) = quota_client.call_tool(
            id,
            "ottok_inspect",
            json!({ "path": small_file.to_str().unwrap() }),
        );
        if is_err && payload["errorCode"] == "SESSION_BUDGET_EXCEEDED" {
            hit_quota = true;
            break;
        }
    }
    assert!(hit_quota, "session byte quota was not enforced");

    // Ping still succeeds even after session tool quota is exhausted
    quota_client.send(&json!({ "jsonrpc": "2.0", "id": 421, "method": "ping" }));
    let ping = quota_client.read_response_for_id(421);
    assert!(ping["result"].is_object());
    assert!(quota_client.wait_exit(Duration::from_secs(5)).success());
}

#[test]
fn cancellation_and_stdin_eof_clean_shutdown() {
    let dir = tempdir().unwrap();
    let allow = dir.path();

    // Generate a ~16 MiB file so inspection takes noticeable time on worker thread
    let big_file = allow.join("big_scan.csv");
    {
        let mut f = fs::File::create(&big_file).unwrap();
        writeln!(f, "id,payload,amount").unwrap();
        let row = format!("100001,{},123.45\n", "X".repeat(200));
        for _ in 0..80_000 {
            f.write_all(row.as_bytes()).unwrap();
        }
        f.flush().unwrap();
    }

    // 1. notifications/cancelled cancels queued/in-flight request without blocking ping
    let mut client = McpClient::spawn(&[
        "--allow-dir",
        allow.to_str().unwrap(),
        "--max-concurrent",
        "1",
    ]);
    client.initialize("2024-11-05");

    // Send 2 heavy requests back-to-back with max_concurrent=1: id 502 will be queued behind 501
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 501,
        "method": "tools/call",
        "params": {
            "name": "ottok_inspect",
            "arguments": { "path": big_file.to_str().unwrap(), "delimiter": "," }
        }
    }));
    client.send(&json!({
        "jsonrpc": "2.0",
        "id": 502,
        "method": "tools/call",
        "params": {
            "name": "ottok_inspect",
            "arguments": { "path": big_file.to_str().unwrap(), "delimiter": "," }
        }
    }));
    // Immediately cancel id 501 and id 502, then send ping
    client.send(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": 501 }
    }));
    client.send(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": 502 }
    }));
    client.send(&json!({ "jsonrpc": "2.0", "id": 503, "method": "ping" }));

    let mut saw_ping = false;
    let mut saw_cancelled_error = false;
    let mut seen_ids = HashSet::new();
    while seen_ids.len() < 3 {
        let msg = client.read_msg();
        if let Some(id) = msg.get("id").and_then(Value::as_i64) {
            seen_ids.insert(id);
            if id == 503 {
                assert!(msg["result"].is_object());
                saw_ping = true;
            }
            if (id == 501 || id == 502)
                && msg.get("error").and_then(|e| e.get("code")) == Some(&json!(-32800))
            {
                saw_cancelled_error = true;
            }
        }
    }
    assert!(saw_ping, "ping response must arrive cleanly");
    assert!(
        saw_cancelled_error,
        "at least one cancelled request must report -32800 Request cancelled"
    );
    assert!(client.wait_exit(Duration::from_secs(5)).success());

    // 2. Stdin EOF while heavy task is in flight -> cancels active workers and exits cleanly
    let mut eof_client = McpClient::spawn(&["--allow-dir", allow.to_str().unwrap()]);
    eof_client.initialize("2024-11-05");
    eof_client.send(&json!({
        "jsonrpc": "2.0",
        "id": 601,
        "method": "tools/call",
        "params": {
            "name": "ottok_inspect",
            "arguments": { "path": big_file.to_str().unwrap(), "delimiter": "," }
        }
    }));
    let status = eof_client.wait_exit(Duration::from_secs(5));
    assert!(
        status.success(),
        "ottok mcp should exit cleanly on stdin EOF"
    );
}

#[test]
fn audit_regression_space_paths_oracle_profile_secrets_and_header_masking() {
    let root = tempdir().unwrap();
    let allow_space = root.path().join("allow dir space");
    let outside_space = root.path().join("outside secret dir");
    fs::create_dir_all(&allow_space).unwrap();
    fs::create_dir_all(&outside_space).unwrap();

    let outside_file = outside_space.join("secret.csv");
    fs::write(&outside_file, "a,b\n1,2\n").unwrap();

    // CSV with header + sensitive columns (for P0-1, P1-3, P2-3)
    let pii_csv = allow_space.join("pii.csv");
    fs::write(
        &pii_csv,
        "id,name,phone,id_no,bank_card,password,email\n\
         1,张三0,13812345670,110101199001011234,6222021234567890,PlainPass0,a0@bank.com\n\
         2,张三1,13812345675,110101199002022345,6222021234567895,PlainPass1,a1@bank.com\n",
    )
    .unwrap();
    let pii_csv_right = allow_space.join("pii_right.csv");
    fs::write(
        &pii_csv_right,
        "id,name,phone,id_no,bank_card,password,email\n\
         1,张三0,13812345670,110101199001011234,6222021234567890,PlainPass0,a0@bank.com\n\
         2,李四2,13812345679,110101199002022345,6222021234567895,PlainPass2,a2@bank.com\n",
    )
    .unwrap();

    // Headerless CSV (P0-1 Vector B)
    let headerless_csv = allow_space.join("headerless.csv");
    fs::write(
        &headerless_csv,
        "张三丰,13812345678,110101199001011234,6222021234567890,alice@bank.com\n\
         李四光,13912345678,110101199002022345,6222029876543210,bob@bank.com\n",
    )
    .unwrap();

    // Multi-line quoted CSV (P1-3)
    let multiline_csv = allow_space.join("multiline.csv");
    fs::write(
        &multiline_csv,
        "id,note,name,password\n1,\"line1\nline2\",张三丰,QuotePass99\n",
    )
    .unwrap();

    // Short CSV for tail header preservation (P2-3)
    let short_csv = allow_space.join("short.csv");
    fs::write(
        &short_csv,
        "姓名,手机,密码\n张三丰,13812345678,ShortPass99\n",
    )
    .unwrap();

    // Comprehensive secrets file (P0-2; assemble synthetic sk_live fixture dynamically to avoid static secret scanner false positives)
    let synthetic_stripe = format!("{}{}", "sk_", "live_51AbCdEfGhIjKlMnOpQrStUv");
    let secrets_log = allow_space.join("secrets.log");
    fs::write(
        &secrets_log,
        format!(
            "2026-12-29 10:00:01 ERROR [main] AuthException: Bearer ab1SecretTokenXYZ key=sk-a1bcdefghij token=URL_TOK_99\n\
             Authorization: Basic dXNlcjpCYXNpY1Bhc3M5OQ==\n\
             Cookie: session=COOKIE_SESS_99; JSESSIONID=JSESS_SECRET_88\n\
             DB_PASSWORD=ENV_DB_PASS_99 JWT_SECRET=ENV_JWT_SECRET_99 AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI\n\
             secret_key: YAML_SECRET_KEY_99 stripe={synthetic_stripe}\n\
             url=postgres://admin:PG_URL_PASS_99@db.internal:5432/prod?token=URL_TOK_SECRET_99\n\
             -----BEGIN RSA PRIVATE KEY-----\n\
             PEM_PRIVATE_KEY_BODY_99\n\
             -----END RSA PRIVATE KEY-----\n"
        ),
    )
    .unwrap();

    // 1. Masked mode checks
    let mut client = McpClient::spawn(&["--allow-dir", allow_space.to_str().unwrap()]);
    client.initialize("2024-11-05");

    // P1-1: space-containing path outside allow dir must NOT leak parent dir name
    let (is_err, res) = client.call_tool(
        701,
        "ottok_sniff",
        json!({ "path": outside_file.to_str().unwrap() }),
    );
    assert!(is_err);
    assert_eq!(res["errorCode"], "PATH_DENIED");
    assert!(
        !res["message"]
            .as_str()
            .unwrap()
            .contains("outside secret dir"),
        "error message leaked parent dir with space: {res}"
    );

    // P1-2: outside-jail paths (existent, missing, dir, /dev/null) return identical generic PATH_DENIED
    #[cfg(unix)]
    {
        let mut codes = Vec::new();
        let mut msgs = Vec::new();
        for (idx, probe) in [
            "/etc/hosts",
            "/etc/definitely_nonexistent_98765",
            "/etc",
            "/dev/null",
        ]
        .iter()
        .enumerate()
        {
            let (is_err, r) =
                client.call_tool(710 + idx as i64, "ottok_inspect", json!({ "path": probe }));
            assert!(is_err, "outside path {probe} must fail");
            codes.push(r["errorCode"].as_str().unwrap().to_string());
            msgs.push(r["message"].as_str().unwrap().to_string());
        }
        assert!(codes.iter().all(|c| c == "PATH_DENIED"), "codes={codes:?}");
        assert!(
            msgs.windows(2).all(|w| w[0] == w[1]),
            "oracle mismatch across outside paths: {msgs:?}"
        );
    }

    // P0-1 Vector A: ottok_profile(hasHeader=false) in Masked mode
    let (is_err, prof_masked) = client.call_tool(
        720,
        "ottok_profile",
        json!({ "path": pii_csv.to_str().unwrap(), "hasHeader": false }),
    );
    assert!(!is_err);
    let prof_masked_str = serde_json::to_string(&prof_masked).unwrap();
    for leak in [
        "13812345670",
        "13812345675",
        "6222021234567890",
        "张三0",
        "PlainPass0",
    ] {
        assert!(
            !prof_masked_str.contains(leak),
            "ottok_profile(hasHeader=false, masked) leaked {leak}: {prof_masked_str}"
        );
    }

    // P0-1 Vector B: headerless CSV with default hasHeader=true
    let (is_err, prof_hl) = client.call_tool(
        721,
        "ottok_profile",
        json!({ "path": headerless_csv.to_str().unwrap() }),
    );
    assert!(!is_err);
    let prof_hl_str = serde_json::to_string(&prof_hl).unwrap();
    for leak in [
        "张三丰",
        "13812345678",
        "110101199001011234",
        "6222021234567890",
        "alice@bank.com",
    ] {
        assert!(
            !prof_hl_str.contains(leak),
            "ottok_profile(headerless, masked) leaked {leak}: {prof_hl_str}"
        );
    }

    // P1-3: hasHeader=false preview, search, reconcile, and multi-line quoted CSV in Masked mode
    let (is_err, prev_no_hdr) = client.call_tool(
        730,
        "ottok_preview",
        json!({ "path": pii_csv.to_str().unwrap(), "hasHeader": false }),
    );
    assert!(!is_err);
    let prev_no_hdr_str = serde_json::to_string(&prev_no_hdr).unwrap();
    for leak in ["张三0", "PlainPass0", "13812345670"] {
        assert!(
            !prev_no_hdr_str.contains(leak),
            "preview(hasHeader=false) leaked {leak}: {prev_no_hdr_str}"
        );
    }

    let (is_err, search_res) = client.call_tool(
        731,
        "ottok_search",
        json!({ "path": pii_csv.to_str().unwrap(), "query": "PlainPass0" }),
    );
    assert!(!is_err);
    let search_str = serde_json::to_string(&search_res).unwrap();
    for leak in ["张三0", "PlainPass0", "13812345670"] {
        assert!(
            !search_str.contains(leak),
            "ottok_search(masked) leaked {leak}: {search_str}"
        );
    }

    let (is_err, rec_res) = client.call_tool(
        732,
        "ottok_reconcile",
        json!({
            "leftPath": pii_csv.to_str().unwrap(),
            "rightPath": pii_csv_right.to_str().unwrap(),
            "keyColumn": 0
        }),
    );
    assert!(!is_err);
    let rec_str = serde_json::to_string(&rec_res).unwrap();
    for leak in ["张三1", "李四2", "PlainPass1", "PlainPass2"] {
        assert!(
            !rec_str.contains(leak),
            "ottok_reconcile(masked) leaked {leak}: {rec_str}"
        );
    }

    let (is_err, ml_res) = client.call_tool(
        733,
        "ottok_preview",
        json!({ "path": multiline_csv.to_str().unwrap(), "delimiter": "," }),
    );
    assert!(!is_err);
    let ml_str = serde_json::to_string(&ml_res).unwrap();
    for leak in ["张三丰", "QuotePass99"] {
        assert!(
            !ml_str.contains(leak),
            "multiline quoted CSV leaked {leak}: {ml_str}"
        );
    }

    // P2-3: short file tail preserves row 1 header while masking data rows (and reports startLine == 1)
    let (is_err, short_tail) = client.call_tool(
        734,
        "ottok_preview",
        json!({
            "path": short_csv.to_str().unwrap(),
            "mode": "tail",
            "limit": 10,
            "delimiter": ",",
            "hasHeader": true
        }),
    );
    assert!(!is_err);
    assert_eq!(short_tail["data"]["startLine"], 1);
    let lines = short_tail["data"]["lines"].as_array().unwrap();
    assert_eq!(lines[0].as_str().unwrap(), "姓名,手机,密码");
    assert!(!lines[1].as_str().unwrap().contains("张三丰"));
    assert!(!lines[1].as_str().unwrap().contains("13812345678"));
    assert!(!lines[1].as_str().unwrap().contains("ShortPass99"));

    // P0-2: log_analyze & preview redact ALL secret families including fingerprint
    let (is_err, log_res) = client.call_tool(
        740,
        "ottok_log_analyze",
        json!({ "path": secrets_log.to_str().unwrap(), "topN": 5 }),
    );
    assert!(!is_err);
    let log_str = serde_json::to_string(&log_res).unwrap();
    for secret in [
        "ab1SecretTokenXYZ",
        "SecretTokenXYZ",
        "sk-a1bcdefghij",
        "URL_TOK_99",
        "URL_TOK_SECRET_99",
        "dXNlcjpCYXNpY1Bhc3M5OQ==",
        "COOKIE_SESS_99",
        "JSESS_SECRET_88",
        "ENV_DB_PASS_99",
        "ENV_JWT_SECRET_99",
        "wJalrXUtnFEMI",
        "YAML_SECRET_KEY_99",
        synthetic_stripe.as_str(),
        "PG_URL_PASS_99",
        "PEM_PRIVATE_KEY_BODY_99",
    ] {
        assert!(
            !log_str.contains(secret),
            "ottok_log_analyze leaked secret '{secret}': {log_str}"
        );
    }

    // P1-4: unclamped u64::MAX maxDurationMs / maxTotalBytes must clamp safely without panicking
    let (is_err, dir_res) = client.call_tool(
        750,
        "ottok_inspect_dir",
        json!({
            "path": allow_space.to_str().unwrap(),
            "maxDurationMs": u64::MAX,
            "maxTotalBytes": u64::MAX
        }),
    );
    assert!(!is_err, "clamped u64::MAX inspect_dir failed: {dir_res}");

    // P1-5: skipFooterLines > 256 rejected
    let (is_err, skip_err) = client.call_tool(
        751,
        "ottok_inspect",
        json!({
            "path": pii_csv.to_str().unwrap(),
            "skipFooterLines": 1000
        }),
    );
    assert!(is_err);
    assert_eq!(skip_err["errorCode"], "INVALID_ARGUMENTS");

    // P2-3: explicit "id": null returns JSON-RPC -32600 instead of being silently ignored
    client.send(&json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }));
    let null_id_resp = client.read_msg();
    assert_eq!(null_id_resp["error"]["code"], -32600);

    assert!(client.wait_exit(Duration::from_secs(5)).success());

    // 2. Raw mode STILL redacts ALL P0-2 secrets
    let mut raw_client = McpClient::spawn(&[
        "--allow-dir",
        allow_space.to_str().unwrap(),
        "--data-level",
        "raw",
    ]);
    raw_client.initialize("2024-11-05");
    let (is_err, raw_prev) = raw_client.call_tool(
        760,
        "ottok_preview",
        json!({ "path": secrets_log.to_str().unwrap(), "limit": 20 }),
    );
    assert!(!is_err);
    let raw_str = serde_json::to_string(&raw_prev).unwrap();
    for secret in [
        "ab1SecretTokenXYZ",
        "sk-a1bcdefghij",
        "URL_TOK_99",
        "URL_TOK_SECRET_99",
        "dXNlcjpCYXNpY1Bhc3M5OQ==",
        "COOKIE_SESS_99",
        "JSESS_SECRET_88",
        "ENV_DB_PASS_99",
        "ENV_JWT_SECRET_99",
        "wJalrXUtnFEMI",
        "YAML_SECRET_KEY_99",
        synthetic_stripe.as_str(),
        "PG_URL_PASS_99",
        "PEM_PRIVATE_KEY_BODY_99",
    ] {
        assert!(
            !raw_str.contains(secret),
            "raw mode preview leaked secret '{secret}': {raw_str}"
        );
    }
    assert!(raw_client.wait_exit(Duration::from_secs(5)).success());

    // 3. P1-5: Final serialized JSON-RPC wire frame strictly <= max_response_bytes even with quote-heavy payload
    let quote_file = allow_space.join("quotes.txt");
    let quote_body: String = (0..40)
        .map(|i| format!("\"field_{i}\":\"value_\\\"quoted\\\"_{i}\"\n"))
        .collect();
    fs::write(&quote_file, quote_body).unwrap();

    let mut wire_client = McpClient::spawn(&[
        "--allow-dir",
        allow_space.to_str().unwrap(),
        "--max-response-bytes",
        "1024",
    ]);
    wire_client.initialize("2024-11-05");
    wire_client.send(&json!({
        "jsonrpc": "2.0",
        "id": 770,
        "method": "tools/call",
        "params": {
            "name": "ottok_preview",
            "arguments": { "path": quote_file.to_str().unwrap(), "limit": 40 }
        }
    }));
    let (raw_wire_line, wire_msg) = wire_client.read_raw_response_for_id(770);
    assert!(
        raw_wire_line.len() <= 1024,
        "FINAL JSON-RPC wire frame {} bytes exceeded max_response_bytes 1024",
        raw_wire_line.len()
    );
    let inner_text = wire_msg["result"]["content"][0]["text"].as_str().unwrap();
    let inner_json: Value = serde_json::from_str(inner_text).unwrap();
    assert_eq!(inner_json["tool"], "ottok_preview");
    assert_eq!(inner_json["dataLevel"], "MASKED");
    assert_eq!(inner_json["budget"]["truncated"], true);
    assert!(wire_client.wait_exit(Duration::from_secs(5)).success());
}

#[test]
fn gb18030_chinese_csv_and_large_file_tail_start_line_regression() {
    let dir = tempdir().unwrap();
    let allow = dir.path();

    // Exact GB18030+CRLF bytes for:
    // "交易号,姓名,手机号,金额,备注\r\nTX001,张三丰,13812345678,100.50,正常入账\r\nTX002,李四光,13987654321,200.00,正常入账\r\n"
    let gb18030_bytes: &[u8] = &[
        189, 187, 210, 215, 186, 197, 44, 208, 213, 195, 251, 44, 202, 214, 187, 250, 186, 197, 44,
        189, 240, 182, 238, 44, 177, 184, 215, 162, 13, 10, 84, 88, 48, 48, 49, 44, 213, 197, 200,
        253, 183, 225, 44, 49, 51, 56, 49, 50, 51, 52, 53, 54, 55, 56, 44, 49, 48, 48, 46, 53, 48,
        44, 213, 253, 179, 163, 200, 235, 213, 203, 13, 10, 84, 88, 48, 48, 50, 44, 192, 238, 203,
        196, 185, 226, 44, 49, 51, 57, 56, 55, 54, 53, 52, 51, 50, 49, 44, 50, 48, 48, 46, 48, 48,
        44, 213, 253, 179, 163, 200, 235, 213, 203, 13, 10,
    ];
    let gbk_csv = allow.join("finance_gb18030.csv");
    fs::write(&gbk_csv, gb18030_bytes).unwrap();

    // Large file (> 320 KiB) so tail scan starts mid-file (pos > 0) and reports startLine: null
    let large_csv = allow.join("large_tail.csv");
    {
        let mut f = fs::File::create(&large_csv).unwrap();
        writeln!(f, "id,姓名,手机号,金额").unwrap();
        for i in 1..=6000 {
            writeln!(f, "TX{i:06},张三丰,13812345678,{}.00,{}", i, "P".repeat(32)).unwrap();
        }
        f.flush().unwrap();
    }

    let mut client = McpClient::spawn(&["--allow-dir", allow.to_str().unwrap()]);
    client.initialize("2024-11-05");

    // 1. GB18030 ottok_sniff infers delimiter ',' and 5 columns with CRLF
    let (is_err, sniff_res) = client.call_tool(
        801,
        "ottok_sniff",
        json!({ "path": gbk_csv.to_str().unwrap() }),
    );
    assert!(!is_err, "gb18030 sniff failed: {sniff_res}");
    assert_eq!(sniff_res["data"]["suggestedDelimiter"], ",");
    assert_eq!(sniff_res["data"]["estimatedColumns"], 5);
    assert_eq!(sniff_res["data"]["lineEnding"], "CRLF");
    assert_eq!(sniff_res["data"]["hasUtf8Bom"], false);

    // 2. GB18030 ottok_profile profiles non-zero rows/columns with clean Chinese headers & masked PII
    let (is_err, prof_res) = client.call_tool(
        802,
        "ottok_profile",
        json!({ "path": gbk_csv.to_str().unwrap(), "delimiter": "," }),
    );
    assert!(!is_err, "gb18030 profile failed: {prof_res}");
    assert_eq!(prof_res["data"]["totalRows"], 2);
    assert_eq!(prof_res["data"]["columnCount"], 5);
    let cols = prof_res["data"]["columns"].as_array().unwrap();
    assert_eq!(cols[1]["name"], "姓名");
    assert_eq!(cols[2]["name"], "手机号");
    assert_eq!(cols[3]["name"], "金额");
    assert_eq!(cols[4]["name"], "备注");
    let prof_str = serde_json::to_string(&prof_res).unwrap();
    assert!(
        !prof_str.contains('\u{FFFD}'),
        "mojibake in profile: {prof_str}"
    );
    assert!(
        !prof_str.contains("张三丰"),
        "PII leaked in profile: {prof_str}"
    );
    assert!(
        !prof_str.contains("13812345678"),
        "phone leaked in profile: {prof_str}"
    );

    // 3. GB18030 ottok_search matches Chinese query with zero mojibake and masks PII
    let (is_err, search_res) = client.call_tool(
        803,
        "ottok_search",
        json!({ "path": gbk_csv.to_str().unwrap(), "query": "张三丰" }),
    );
    assert!(!is_err, "gb18030 search failed: {search_res}");
    assert_eq!(search_res["data"]["totalMatches"], 1);
    let preview = search_res["data"]["matches"][0]["preview"]
        .as_str()
        .unwrap();
    assert!(
        !preview.contains('\u{FFFD}'),
        "mojibake in search preview: {preview}"
    );
    assert!(
        preview.contains("正常入账"),
        "clean Chinese business text expected in preview: {preview}"
    );
    assert!(
        !preview.contains("张三丰") && !preview.contains("13812345678"),
        "PII leaked in search preview: {preview}"
    );

    // 4. Large-file ottok_preview(mode="tail") returns startLine: null when pos > 0, and masks PII
    let (is_err, tail_res) = client.call_tool(
        804,
        "ottok_preview",
        json!({
            "path": large_csv.to_str().unwrap(),
            "mode": "tail",
            "limit": 5,
            "delimiter": ",",
            "hasHeader": true
        }),
    );
    assert!(!is_err, "large tail preview failed: {tail_res}");
    assert!(
        tail_res["data"]["startLine"].is_null(),
        "mid-file tail preview must return startLine: null, got: {}",
        tail_res["data"]["startLine"]
    );
    let tail_lines = tail_res["data"]["lines"].as_array().unwrap();
    assert_eq!(tail_lines.len(), 5);
    let tail_str = serde_json::to_string(&tail_res).unwrap();
    assert!(tail_str.contains("TX006000"));
    assert!(!tail_str.contains("张三丰") && !tail_str.contains("13812345678"));

    assert!(client.wait_exit(Duration::from_secs(5)).success());
}

#[test]
fn pr21_review_regressions_raw_credential_columns_wire_metadata_long_id_and_max_duration() {
    let dir = tempdir().unwrap();
    let allow = dir.path();

    // 1. Structured credential columns across preview/profile/search/reconcile in RAW mode (P1-01)
    let cred_left = allow.join("creds_left.csv");
    let cred_right = allow.join("creds_right.csv");
    let mut left_rows = String::from("id,name,phone,password,口令,session_id,max_tokens\n");
    let mut right_rows = String::from("id,name,phone,password,口令,session_id,max_tokens\n");
    for i in 1..=6 {
        left_rows.push_str(&format!(
            "{i},Alice{i},1381234567{i},RawSecretPass{i},99887766{i},SessVal{i},4096\n"
        ));
        let right_pass = if i == 2 {
            "ChangedSecretPass2".to_string()
        } else {
            format!("RawSecretPass{i}")
        };
        right_rows.push_str(&format!(
            "{i},Alice{i},1381234567{i},{right_pass},99887766{i},SessVal{i},4096\n"
        ));
    }
    fs::write(&cred_left, &left_rows).unwrap();
    fs::write(&cred_right, &right_rows).unwrap();

    let mut raw_client = McpClient::spawn(&[
        "--allow-dir",
        allow.to_str().unwrap(),
        "--data-level",
        "raw",
    ]);
    raw_client.initialize("2024-11-05");

    // 1a. ottok_preview (head, startLine=2, tail, hasHeader=false) in Raw mode
    for (req_id, args) in [
        (
            901,
            json!({ "path": cred_left.to_str().unwrap(), "mode": "head", "startLine": 1, "limit": 10 }),
        ),
        (
            902,
            json!({ "path": cred_left.to_str().unwrap(), "mode": "head", "startLine": 2, "limit": 10 }),
        ),
        (
            903,
            json!({ "path": cred_left.to_str().unwrap(), "mode": "tail", "limit": 3 }),
        ),
        (
            904,
            json!({ "path": cred_left.to_str().unwrap(), "mode": "head", "startLine": 1, "limit": 10, "hasHeader": false }),
        ),
    ] {
        let (is_err, res) = raw_client.call_tool(req_id, "ottok_preview", args);
        assert!(!is_err, "raw preview {req_id} failed: {res}");
        let s = serde_json::to_string(&res).unwrap();
        // Non-credential PII & benign counter stay raw in Raw mode
        assert!(
            s.contains("1381234567"),
            "raw mode should preserve phone: {s}"
        );
        assert!(
            s.contains("4096"),
            "raw mode should preserve max_tokens: {s}"
        );
        // Structured credential columns MUST ALWAYS be redacted even in Raw mode!
        for secret in ["RawSecretPass", "99887766", "SessVal"] {
            assert!(
                !s.contains(secret),
                "raw preview {req_id} leaked credential column '{secret}': {s}"
            );
        }
    }

    // 1b. ottok_profile in Raw mode redacts topValues & suppresses numeric stats on credential columns
    let (is_err, prof_raw) = raw_client.call_tool(
        905,
        "ottok_profile",
        json!({ "path": cred_left.to_str().unwrap(), "delimiter": ",", "topK": 5 }),
    );
    assert!(!is_err, "raw profile failed: {prof_raw}");
    let prof_str = serde_json::to_string(&prof_raw).unwrap();
    for secret in ["RawSecretPass", "99887766", "SessVal"] {
        assert!(
            !prof_str.contains(secret),
            "raw profile leaked credential '{secret}': {prof_str}"
        );
    }
    let cols = prof_raw["data"]["columns"].as_array().unwrap();
    // Column 4 ("口令") is numeric credential -> numericMin/Max/Sum must be suppressed even in Raw
    assert!(cols[4]["numericMin"].is_null());
    assert!(cols[4]["numericMax"].is_null());
    assert!(cols[4]["numericSum"].is_null());

    // 1c. ottok_search in Raw mode redacts credential columns
    let (is_err, search_raw) = raw_client.call_tool(
        906,
        "ottok_search",
        json!({ "path": cred_left.to_str().unwrap(), "query": "Alice2" }),
    );
    assert!(!is_err, "raw search failed: {search_raw}");
    let search_str = serde_json::to_string(&search_raw).unwrap();
    assert!(search_str.contains("Alice2"));
    for secret in ["RawSecretPass2", "998877662", "SessVal2"] {
        assert!(
            !search_str.contains(secret),
            "raw search leaked credential '{secret}': {search_str}"
        );
    }

    // 1d. ottok_reconcile in Raw mode redacts credential columns in diffs
    let (is_err, rec_raw) = raw_client.call_tool(
        907,
        "ottok_reconcile",
        json!({
            "leftPath": cred_left.to_str().unwrap(),
            "rightPath": cred_right.to_str().unwrap(),
            "keyColumn": 0
        }),
    );
    assert!(!is_err, "raw reconcile failed: {rec_raw}");
    let rec_str = serde_json::to_string(&rec_raw).unwrap();
    for secret in [
        "RawSecretPass2",
        "ChangedSecretPass2",
        "998877662",
        "SessVal2",
    ] {
        assert!(
            !rec_str.contains(secret),
            "raw reconcile leaked credential '{secret}': {rec_str}"
        );
    }

    // 2. P2-03: maxDurationMs accepted cleanly on non-dir tools (ottok_inspect, ottok_preview, ottok_profile, ottok_search)
    for (req_id, tool_name, args) in [
        (
            910,
            "ottok_inspect",
            json!({ "path": cred_left.to_str().unwrap(), "maxDurationMs": 5000 }),
        ),
        (
            911,
            "ottok_preview",
            json!({ "path": cred_left.to_str().unwrap(), "limit": 3, "maxDurationMs": 5000 }),
        ),
        (
            912,
            "ottok_profile",
            json!({ "path": cred_left.to_str().unwrap(), "maxDurationMs": 5000 }),
        ),
        (
            913,
            "ottok_search",
            json!({ "path": cred_left.to_str().unwrap(), "query": "Alice1", "maxDurationMs": 5000 }),
        ),
        (
            914,
            "ottok_sniff",
            json!({ "path": cred_left.to_str().unwrap(), "maxDurationMs": 5000 }),
        ),
    ] {
        let (is_err, res) = raw_client.call_tool(req_id, tool_name, args);
        assert!(
            !is_err,
            "{tool_name} must accept maxDurationMs cleanly: {res}"
        );
    }
    assert!(raw_client.wait_exit(Duration::from_secs(5)).success());

    // 3. P2-01: wire-budget trimming recomputes returnedLines/returnedBytes/omittedItems accurately across caps
    let wire_csv = allow.join("wire_lines.csv");
    let mut wire_body = String::from("id,msg\n");
    for i in 1..=60 {
        wire_body.push_str(&format!(
            "{i:03},\"row_payload_{i:03}_{}\"\n",
            "Q".repeat(48)
        ));
    }
    fs::write(&wire_csv, &wire_body).unwrap();

    for cap in [850usize, 1500, 2100, 2400] {
        let cap_str = cap.to_string();
        let mut cap_client = McpClient::spawn(&[
            "--allow-dir",
            allow.to_str().unwrap(),
            "--max-response-bytes",
            &cap_str,
        ]);
        cap_client.initialize("2024-11-05");
        cap_client.send(&json!({
            "jsonrpc": "2.0",
            "id": 920,
            "method": "tools/call",
            "params": {
                "name": "ottok_preview",
                "arguments": { "path": wire_csv.to_str().unwrap(), "limit": 60 }
            }
        }));
        let (raw_line, msg) = cap_client.read_raw_response_for_id(920);
        assert!(
            raw_line.len() <= cap,
            "cap={cap}: wire frame {} bytes exceeded cap",
            raw_line.len()
        );
        let text = msg["result"]["content"][0]["text"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(parsed["budget"]["truncated"], true);
        if let Some(actual_lines) = parsed["data"]["lines"].as_array() {
            let actual_len = actual_lines.len() as u64;
            let actual_bytes: u64 = actual_lines
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.len() as u64)
                .sum();
            assert_eq!(
                parsed["budget"]["returnedLines"].as_u64(),
                Some(actual_len),
                "cap={cap}: budget.returnedLines != data.lines.len()"
            );
            assert_eq!(
                parsed["data"]["returnedLines"].as_u64(),
                Some(actual_len),
                "cap={cap}: data.returnedLines != data.lines.len()"
            );
            let expected_data_json_bytes =
                serde_json::to_vec(&parsed["data"]).unwrap().len() as u64;
            assert_eq!(
                parsed["budget"]["returnedBytes"].as_u64(),
                Some(expected_data_json_bytes),
                "cap={cap}: budget.returnedBytes != serialized data bytes"
            );
            assert_eq!(
                parsed["data"]["returnedBytes"].as_u64(),
                Some(actual_bytes),
                "cap={cap}: data.returnedBytes != sum(line.len())"
            );
            assert_eq!(parsed["data"]["truncated"], true);
        }
        assert!(cap_client.wait_exit(Duration::from_secs(5)).success());
    }

    // 4. P2-02: 200-char string request id under --max-response-bytes 256 stays strictly <= 256 B on wire
    let mut id_client = McpClient::spawn(&[
        "--allow-dir",
        allow.to_str().unwrap(),
        "--max-response-bytes",
        "256",
    ]);
    id_client.initialize("2024-11-05");
    let long_id = "I".repeat(200);
    id_client.send(&json!({
        "jsonrpc": "2.0",
        "id": long_id,
        "method": "tools/call",
        "params": {
            "name": "ottok_sniff",
            "arguments": { "path": cred_left.to_str().unwrap() }
        }
    }));
    let mut raw_resp = String::new();
    let n = id_client.stdout.read_line(&mut raw_resp).unwrap();
    assert!(n > 0);
    assert!(
        raw_resp.len() <= 256,
        "long-id response {} bytes exceeded 256 B wire cap: {raw_resp}",
        raw_resp.len()
    );
    let parsed_err: Value = serde_json::from_str(raw_resp.trim()).unwrap();
    assert!(parsed_err["id"].is_null());
    assert_eq!(parsed_err["error"]["code"], -32600);

    // Server stays healthy for subsequent short-id ping
    id_client.send(&json!({ "jsonrpc": "2.0", "id": 999, "method": "ping" }));
    let ping_resp = id_client.read_response_for_id(999);
    assert!(ping_resp["result"].is_object());
    assert!(id_client.wait_exit(Duration::from_secs(5)).success());
}

#[test]
fn profile_ultra_wide_jagged_and_wire_budget_sha256_integrity() {
    let dir = tempdir().unwrap();
    let allow = dir.path();

    // 1. P1-1: 70,001-column ultra-wide CSV
    let wide_csv = allow.join("ultra_wide_70001.csv");
    {
        let mut f = fs::File::create(&wide_csv).unwrap();
        let mut header = String::with_capacity(70_001 * 4);
        let mut row = String::with_capacity(70_001 * 2);
        for i in 0..70_001usize {
            if i > 0 {
                header.push(',');
                row.push(',');
            }
            header.push('c');
            header.push_str(&i.to_string());
            row.push('1');
        }
        header.push('\n');
        row.push('\n');
        f.write_all(header.as_bytes()).unwrap();
        f.write_all(row.as_bytes()).unwrap();
        f.flush().unwrap();
    }

    // 2. P1-2: Jagged CSV (a,b\n1,2\n3,4,5)
    let jagged_csv = allow.join("jagged.csv");
    fs::write(&jagged_csv, "a,b\n1,2\n3,4,5\n").unwrap();

    // Check P1-1 in both metadata & masked modes, and P1-2 in masked mode
    for level in ["metadata", "masked"] {
        let mut client = McpClient::spawn(&[
            "--allow-dir",
            allow.to_str().unwrap(),
            "--data-level",
            level,
        ]);
        client.initialize("2024-11-05");

        let (is_err, wide_res) = client.call_tool(
            1001,
            "ottok_profile",
            json!({ "path": wide_csv.to_str().unwrap(), "delimiter": "," }),
        );
        assert!(!is_err, "ultra-wide profile ({level}) failed: {wide_res}");
        let cols = wide_res["data"]["columns"].as_array().unwrap();
        assert!(
            cols.len() <= 1024,
            "ultra-wide profile ({level}) columns.len()={} exceeded 1024",
            cols.len()
        );
        assert_eq!(
            wide_res["budget"]["truncated"], true,
            "ultra-wide profile ({level}) must set budget.truncated=true: {wide_res}"
        );
        assert!(
            wide_res["budget"]["omittedItems"].as_u64().unwrap_or(0) > 0,
            "ultra-wide profile ({level}) must report omittedItems > 0: {wide_res}"
        );

        let (is_err, jag_res) = client.call_tool(
            1002,
            "ottok_profile",
            json!({ "path": jagged_csv.to_str().unwrap(), "delimiter": "," }),
        );
        assert!(!is_err, "jagged profile ({level}) failed: {jag_res}");
        assert_eq!(jag_res["data"]["totalRows"], 2);
        let jag_cols = jag_res["data"]["columns"].as_array().unwrap();
        assert_eq!(jag_cols.len(), 3);
        assert_eq!(jag_cols[2]["emptyCount"], 1);
        assert_eq!(jag_cols[2]["nonEmptyCount"], 1);
        assert_eq!(jag_cols[2]["emptyRate"].as_f64(), Some(50.0));
        for col in jag_cols {
            let empty = col["emptyCount"].as_u64().unwrap();
            let non_empty = col["nonEmptyCount"].as_u64().unwrap();
            assert_eq!(
                empty + non_empty,
                2,
                "invariant emptyCount + nonEmptyCount == totalRows violated: {col}"
            );
        }

        assert!(client.wait_exit(Duration::from_secs(5)).success());
    }

    // 3. P2-1: ottok_inspect under tight --max-response-bytes (650 & 400) MUST NEVER truncate sha256
    for cap in [650usize, 400] {
        let cap_str = cap.to_string();
        let mut client = McpClient::spawn(&[
            "--allow-dir",
            allow.to_str().unwrap(),
            "--max-response-bytes",
            &cap_str,
        ]);
        client.initialize("2024-11-05");
        client.send(&json!({
            "jsonrpc": "2.0",
            "id": 1010,
            "method": "tools/call",
            "params": {
                "name": "ottok_inspect",
                "arguments": { "path": jagged_csv.to_str().unwrap(), "delimiter": "," }
            }
        }));
        let (raw_line, msg) = client.read_raw_response_for_id(1010);
        assert!(
            raw_line.len() <= cap,
            "cap={cap}: wire frame {} exceeded cap: {raw_line}",
            raw_line.len()
        );
        let is_error = msg["result"]["isError"].as_bool().unwrap();
        let text = msg["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            !text.contains("...[truncated]"),
            "cap={cap}: ottok_inspect must NEVER corrupt structured fields like sha256: {text}"
        );
        let parsed: Value = serde_json::from_str(text).unwrap();
        if is_error {
            assert_eq!(parsed["errorCode"], "RESPONSE_BUDGET_TOO_SMALL");
        } else {
            let sha = parsed["data"]["sha256"].as_str().unwrap();
            assert_eq!(
                sha.len(),
                64,
                "cap={cap}: sha256 must remain full 64 hex chars"
            );
            assert!(sha.chars().all(|c| c.is_ascii_hexdigit()));
        }
        assert!(client.wait_exit(Duration::from_secs(5)).success());
    }
}

#[test]
fn round4_boundary_regressions_cols_1025_and_257_byte_password_headers() {
    let dir = tempdir().unwrap();
    let allow = dir.path();

    // 1. P1-1: 1,025-column CSV with synthetic `password` at column 1,025 (1-based, index 1024)
    let wide_1025_left = allow.join("cols_1025_left.csv");
    let wide_1025_right = allow.join("cols_1025_right.csv");
    {
        let mut hdr = String::from("id");
        let mut row_l = String::from("K1");
        let mut row_r = String::from("K1");
        for _ in 1..1024 {
            hdr.push_str(",c");
            row_l.push_str(",1");
            row_r.push_str(",1");
        }
        hdr.push_str(",password\n");
        row_l.push_str(",Col1025SecretLeft99\n");
        row_r.push_str(",Col1025SecretRight88\n");
        fs::write(&wide_1025_left, format!("{hdr}{row_l}")).unwrap();
        fs::write(&wide_1025_right, format!("{hdr}{row_r}")).unwrap();
    }

    // 2. P1-2: 255 / 256 / 257-byte `_password` headers + two distinct 257-byte headers sharing 256-byte prefix
    let long_hdr_csv = allow.join("long_headers.csv");
    {
        let suffix = "_password";
        let h255 = format!("{}{suffix}", "p".repeat(255 - suffix.len()));
        let h256 = format!("{}{suffix}", "q".repeat(256 - suffix.len()));
        let h257 = format!("{}{suffix}", "r".repeat(257 - suffix.len()));
        let shared_256 = "s".repeat(256);
        let dup_a = format!("{shared_256}A");
        let dup_b = format!("{shared_256}B");
        assert_eq!(h255.len(), 255);
        assert_eq!(h256.len(), 256);
        assert_eq!(h257.len(), 257);
        assert_eq!(dup_a.len(), 257);
        assert_eq!(dup_b.len(), 257);

        let content = format!(
            "id,{h255},{h256},{h257},{dup_a},{dup_b}\n\
             1,Sec255Val,Sec256Val,Sec257Val,ValA,ValB\n\
             2,Sec255Val,Sec256Val,Sec257Val,ValA2,ValB2\n"
        );
        fs::write(&long_hdr_csv, content).unwrap();
    }

    for level in ["masked", "raw"] {
        let mut client = McpClient::spawn(&[
            "--allow-dir",
            allow.to_str().unwrap(),
            "--data-level",
            level,
        ]);
        client.initialize("2024-11-05");

        // 1a. ottok_preview (head & startLine=2) on 1,025-col CSV
        let (is_err, prev_head) = client.call_tool(
            1101,
            "ottok_preview",
            json!({
                "path": wide_1025_left.to_str().unwrap(),
                "mode": "head",
                "startLine": 1,
                "limit": 5,
                "maxLineBytes": 4096,
                "delimiter": ","
            }),
        );
        assert!(
            !is_err,
            "1025-col preview head ({level}) failed: {prev_head}"
        );
        let prev_head_str = serde_json::to_string(&prev_head).unwrap();
        assert!(
            !prev_head_str.contains("Col1025SecretLeft99"),
            "1025-col preview head ({level}) leaked col 1025 password: {prev_head_str}"
        );
        assert!(
            prev_head_str.contains("[REDACTED_SECRET]") || prev_head_str.contains("***"),
            "1025-col preview head ({level}) expected redaction marker: {prev_head_str}"
        );

        let (is_err, prev_row2) = client.call_tool(
            1102,
            "ottok_preview",
            json!({
                "path": wide_1025_left.to_str().unwrap(),
                "mode": "head",
                "startLine": 2,
                "limit": 5,
                "maxLineBytes": 4096,
                "delimiter": ","
            }),
        );
        assert!(
            !is_err,
            "1025-col preview row2 ({level}) failed: {prev_row2}"
        );
        let prev_row2_str = serde_json::to_string(&prev_row2).unwrap();
        assert!(
            !prev_row2_str.contains("Col1025SecretLeft99"),
            "1025-col preview row2 ({level}) leaked col 1025 password: {prev_row2_str}"
        );

        // 1b. ottok_search on 1,025-col CSV
        let (is_err, search_1025) = client.call_tool(
            1103,
            "ottok_search",
            json!({
                "path": wide_1025_left.to_str().unwrap(),
                "query": "Col1025SecretLeft99",
                "delimiter": ","
            }),
        );
        assert!(!is_err, "1025-col search ({level}) failed: {search_1025}");
        assert_eq!(search_1025["data"]["totalMatches"], 1);
        let search_str = serde_json::to_string(&search_1025).unwrap();
        assert!(
            !search_str.contains("Col1025SecretLeft99"),
            "1025-col search ({level}) leaked col 1025 password: {search_str}"
        );

        // 1c. ottok_reconcile on 1,025-col CSV (keyColumn = 1024 -> password column)
        let (is_err, rec_1025) = client.call_tool(
            1104,
            "ottok_reconcile",
            json!({
                "leftPath": wide_1025_left.to_str().unwrap(),
                "rightPath": wide_1025_right.to_str().unwrap(),
                "keyColumn": 1024,
                "delimiter": ","
            }),
        );
        assert!(!is_err, "1025-col reconcile ({level}) failed: {rec_1025}");
        let rec_str = serde_json::to_string(&rec_1025).unwrap();
        assert!(
            !rec_str.contains("Col1025SecretLeft99") && !rec_str.contains("Col1025SecretRight88"),
            "1025-col reconcile ({level}) leaked col 1025 password: {rec_str}"
        );

        // 2a. ottok_profile on 255/256/257-byte `_password` headers + disambiguated 257-byte prefixes
        let (is_err, prof_long) = client.call_tool(
            1105,
            "ottok_profile",
            json!({
                "path": long_hdr_csv.to_str().unwrap(),
                "delimiter": ",",
                "topK": 5
            }),
        );
        assert!(!is_err, "long-header profile ({level}) failed: {prof_long}");
        let prof_str = serde_json::to_string(&prof_long).unwrap();
        for secret in ["Sec255Val", "Sec256Val", "Sec257Val"] {
            assert!(
                !prof_str.contains(secret),
                "long-header profile ({level}) leaked {secret}: {prof_str}"
            );
        }
        assert!(
            prof_long["data"]["truncatedHeaders"].as_u64().unwrap_or(0) >= 3,
            "expected truncatedHeaders >= 3 (h257 + dup_a + dup_b), got: {prof_long}"
        );
        let cols = prof_long["data"]["columns"].as_array().unwrap();
        assert_eq!(cols.len(), 6);
        let dup_a_name = cols[4]["name"].as_str().unwrap();
        let dup_b_name = cols[5]["name"].as_str().unwrap();
        assert_ne!(
            dup_a_name, dup_b_name,
            "distinct 257-byte headers sharing 256-byte prefix must not collide: {dup_a_name}"
        );

        // 2b. ottok_preview on 255/256/257-byte `_password` headers
        let (is_err, prev_long) = client.call_tool(
            1106,
            "ottok_preview",
            json!({
                "path": long_hdr_csv.to_str().unwrap(),
                "mode": "head",
                "startLine": 2,
                "limit": 5,
                "delimiter": ","
            }),
        );
        assert!(!is_err, "long-header preview ({level}) failed: {prev_long}");
        let prev_long_str = serde_json::to_string(&prev_long).unwrap();
        for secret in ["Sec255Val", "Sec256Val", "Sec257Val"] {
            assert!(
                !prev_long_str.contains(secret),
                "long-header preview ({level}) leaked {secret}: {prev_long_str}"
            );
        }

        assert!(client.wait_exit(Duration::from_secs(5)).success());
    }
}

#[test]
fn mcp_setup_uninstall_status_and_doctor_cli_e2e() {
    let root = tempdir().unwrap();
    let fake_home = root.path().join("home");
    let data_dir = root.path().join("batch_data");
    fs::create_dir_all(&fake_home).unwrap();
    fs::create_dir_all(&data_dir).unwrap();

    let run_ottok = |args: &[&str]| {
        Command::new(ottok_bin())
            .args(args)
            .env("HOME", &fake_home)
            .env("USERPROFILE", &fake_home)
            .output()
            .expect("run ottok mcp subcommand")
    };

    // 1. Claude Code: pre-populate ~/.claude.json with existing unrelated settings
    let claude_cfg = fake_home.join(".claude.json");
    fs::write(
        &claude_cfg,
        "{\n  \"theme\": \"dark\",\n  \"mcpServers\": {\n    \"other\": { \"command\": \"echo\", \"args\": [\"hi\"] }\n  }\n}\n",
    )
    .unwrap();

    // 1a. Dry-run preview must NOT modify ~/.claude.json
    let out = run_ottok(&[
        "mcp",
        "setup",
        "--host",
        "claude-code",
        "--allow-dir",
        data_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "claude-code setup preview failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(preview["host"], "claude-code");
    assert_eq!(preview["scope"], "user");
    assert_eq!(preview["format"], "json");
    assert_eq!(preview["supportsAutoApply"], true);
    assert_eq!(preview["alreadyConfigured"], false);
    assert!(preview["snippet"].as_str().unwrap().contains("mcpServers"));
    let before_apply = fs::read_to_string(&claude_cfg).unwrap();
    assert!(!before_apply.contains("ottok"));

    // 1b. --apply merges losslessly and creates .bak backup
    let out = run_ottok(&[
        "mcp",
        "setup",
        "--host",
        "claude-code",
        "--allow-dir",
        data_dir.to_str().unwrap(),
        "--apply",
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "claude-code setup --apply failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let applied: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(applied["host"], "claude-code");
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["removed"], false);
    let bak_path = applied["backupPath"].as_str().expect("backupPath expected");
    assert!(
        Path::new(bak_path).is_file(),
        "backup file missing: {bak_path}"
    );

    let merged_claude: Value =
        serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
    assert_eq!(merged_claude["theme"], "dark");
    assert_eq!(merged_claude["mcpServers"]["other"]["command"], "echo");
    assert!(merged_claude["mcpServers"]["ottok"]["command"].is_string());

    // 1c. status --json returns exact 4 supported hosts (no cursor) and reflects claude-code configured
    let out = run_ottok(&["mcp", "status", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let statuses: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(statuses.len(), 4);
    let host_ids: Vec<&str> = statuses
        .iter()
        .map(|s| s["host"].as_str().unwrap())
        .collect();
    assert_eq!(
        host_ids,
        vec!["claude-code", "codex", "antigravity", "generic-json"]
    );
    assert_eq!(statuses[0]["configured"], true);
    assert_eq!(statuses[0]["supportsAutoApply"], true);
    assert_eq!(statuses[3]["supportsAutoApply"], false);
    assert_eq!(statuses[3]["supportsProjectScope"], false);

    // 1d. uninstall --apply removes ottok while preserving theme & sibling server
    let out = run_ottok(&[
        "mcp",
        "uninstall",
        "--host",
        "claude-code",
        "--apply",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(0));
    let uninstalled: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(uninstalled["removed"], true);
    let after_uninstall: Value =
        serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
    assert_eq!(after_uninstall["theme"], "dark");
    assert_eq!(after_uninstall["mcpServers"]["other"]["command"], "echo");
    assert!(after_uninstall["mcpServers"].get("ottok").is_none());

    // 2. Codex TOML merge & uninstall preserving comments and sibling sections
    let codex_dir = fake_home.join(".codex");
    fs::create_dir_all(&codex_dir).unwrap();
    let codex_cfg = codex_dir.join("config.toml");
    fs::write(
        &codex_cfg,
        "# user codex comment\nmodel = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"echo\"\nargs = [\"ok\"]\n",
    )
    .unwrap();

    let out = run_ottok(&[
        "mcp",
        "setup",
        "--host",
        "codex",
        "--allow-dir",
        data_dir.to_str().unwrap(),
        "--apply",
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "codex setup --apply failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let codex_applied: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(codex_applied["applied"], true);
    assert!(codex_applied["backupPath"].is_string());
    let codex_after_apply = fs::read_to_string(&codex_cfg).unwrap();
    assert!(codex_after_apply.contains("# user codex comment"));
    assert!(codex_after_apply.contains("[mcp_servers.other]"));
    assert!(codex_after_apply.contains("[mcp_servers.ottok]"));

    let out = run_ottok(&["mcp", "uninstall", "--host", "codex", "--apply", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let codex_after_uninstall = fs::read_to_string(&codex_cfg).unwrap();
    assert!(codex_after_uninstall.contains("# user codex comment"));
    assert!(codex_after_uninstall.contains("[mcp_servers.other]"));
    assert!(!codex_after_uninstall.contains("[mcp_servers.ottok]"));

    // 3. GenericJson: preview succeeds with supportsAutoApply: false; --apply refused (non-zero)
    let out = run_ottok(&[
        "mcp",
        "setup",
        "--host",
        "generic-json",
        "--allow-dir",
        data_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(0));
    let gen_preview: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(gen_preview["host"], "generic-json");
    assert_eq!(gen_preview["supportsAutoApply"], false);
    assert_eq!(gen_preview["configPath"], "");
    let snippet_json: Value =
        serde_json::from_str(gen_preview["snippet"].as_str().unwrap()).unwrap();
    assert!(snippet_json["mcpServers"]["ottok"]["command"].is_string());

    let out_apply_refused = run_ottok(&[
        "mcp",
        "setup",
        "--host",
        "generic-json",
        "--allow-dir",
        data_dir.to_str().unwrap(),
        "--apply",
    ]);
    assert_ne!(
        out_apply_refused.status.code(),
        Some(0),
        "generic-json --apply must refuse to write"
    );

    // 4. Doctor: real initialize + tools/list 10-tool handshake with exit code 0
    let out = run_ottok(&[
        "mcp",
        "doctor",
        "--allow-dir",
        data_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "mcp doctor failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let doctor: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doctor["ok"], true);
    assert_eq!(doctor["protocolVersion"], "2024-11-05");
    assert_eq!(doctor["toolCount"], 10);
    assert_eq!(doctor["expectedToolCount"], 10);
    assert_eq!(doctor["hostStatuses"].as_array().unwrap().len(), 4);
    assert!(
        doctor["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["ok"] == true)
    );

    // Unhealthy doctor (missing allow-dir) returns exit code 1 with ok: false
    let missing = root.path().join("definitely_missing_dir");
    let out_bad = run_ottok(&[
        "mcp",
        "doctor",
        "--allow-dir",
        missing.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(out_bad.status.code(), Some(1));
    let bad_doctor: Value = serde_json::from_slice(&out_bad.stdout).unwrap();
    assert_eq!(bad_doctor["ok"], false);
}

#[test]
fn mcp_rejects_parent_server_flags_before_subcommand() {
    let root = tempfile::tempdir().unwrap();
    let fake_home = root.path().join("home");
    let data_dir = root.path().join("data");
    fs::create_dir_all(&fake_home).unwrap();
    fs::create_dir_all(&data_dir).unwrap();

    let run_ottok = |args: &[&str]| {
        Command::new(ottok_bin())
            .args(args)
            .env("HOME", &fake_home)
            .env("USERPROFILE", &fake_home)
            .output()
            .expect("failed to execute ottok")
    };

    let data_dir_str = data_dir.to_str().unwrap();

    // 1. `--allow-dir` placed before `doctor` must fail with exit code 2 instead of silently dropping
    let out = run_ottok(&["mcp", "--allow-dir", data_dir_str, "doctor", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty(), "stdout should be empty on arg error");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--allow-dir"), "stderr={stderr}");
    assert!(stderr.contains("doctor"), "stderr={stderr}");

    // 2. `--data-level raw` placed before `setup` must fail with exit code 2
    let out = run_ottok(&[
        "mcp",
        "--data-level",
        "raw",
        "setup",
        "--host",
        "generic-json",
        "--allow-dir",
        data_dir_str,
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty(), "stdout should be empty on arg error");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--data-level"), "stderr={stderr}");
    assert!(stderr.contains("setup"), "stderr={stderr}");

    // 3. Explicit default `--data-level masked` (or alias `--data-tier`) before `setup` must ALSO fail
    let out = run_ottok(&[
        "mcp",
        "--data-level",
        "masked",
        "setup",
        "--host",
        "generic-json",
        "--allow-dir",
        data_dir_str,
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--data-level"), "stderr={stderr}");

    let out = run_ottok(&["mcp", "--data-tier", "metadata", "status", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--data-level"), "stderr={stderr}");

    // 4. Other parent-only server flags before subcommands must also fail with exit code 2
    let cases: Vec<(&str, Vec<&str>)> = vec![
        (
            "--unrestricted-paths",
            vec!["mcp", "--unrestricted-paths", "status", "--json"],
        ),
        (
            "--max-response-bytes",
            vec![
                "mcp",
                "--max-response-bytes",
                "65536",
                "doctor",
                "--allow-dir",
                data_dir_str,
            ],
        ),
        (
            "--max-session-bytes",
            vec!["mcp", "--max-session-bytes", "4194304", "status"],
        ),
        (
            "--max-concurrent",
            vec![
                "mcp",
                "--max-concurrent",
                "4",
                "uninstall",
                "--host",
                "claude-code",
            ],
        ),
        (
            "--max-input-bytes",
            vec!["mcp", "--max-input-bytes", "1048576", "status"],
        ),
    ];
    for (expected_flag, args) in cases {
        let out = run_ottok(&args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit code 2 for {args:?}, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_flag),
            "stderr should mention {expected_flag}: {stderr}"
        );
    }
}

#[test]
fn mcp_setup_round6_concurrency_raw_warnings_and_fail_closed_e2e() {
    let root = tempfile::tempdir().unwrap();
    let fake_home = root.path().join("home");
    let data_dir = root.path().join("data");
    fs::create_dir_all(&fake_home).unwrap();
    fs::create_dir_all(&data_dir).unwrap();
    let data_dir_str = data_dir.to_str().unwrap();

    // 1. Two independent OS processes concurrently applying distinct server names to the same `.claude.json`
    let claude_cfg = fake_home.join(".claude.json");
    fs::write(
        &claude_cfg,
        r#"{"theme":"dark","mcpServers":{"base":{"command":"echo","args":[]}}}"#,
    )
    .unwrap();

    let spawn_apply = |server_name: &str| {
        Command::new(ottok_bin())
            .args([
                "mcp",
                "setup",
                "--host",
                "claude-code",
                "--allow-dir",
                data_dir_str,
                "--server-name",
                server_name,
                "--apply",
                "--json",
            ])
            .env("HOME", &fake_home)
            .env("USERPROFILE", &fake_home)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("failed to spawn ottok setup process")
    };

    let child_one = spawn_apply("one");
    let child_two = spawn_apply("two");
    let out_one = child_one
        .wait_with_output()
        .expect("failed to wait for child one");
    let out_two = child_two
        .wait_with_output()
        .expect("failed to wait for child two");

    assert_eq!(
        out_one.status.code(),
        Some(0),
        "concurrent process one failed: {}",
        String::from_utf8_lossy(&out_one.stderr)
    );
    assert_eq!(
        out_two.status.code(),
        Some(0),
        "concurrent process two failed: {}",
        String::from_utf8_lossy(&out_two.stderr)
    );

    let res_one: Value = serde_json::from_slice(&out_one.stdout).unwrap();
    let res_two: Value = serde_json::from_slice(&out_two.stdout).unwrap();
    let bak_one = res_one["backupPath"].as_str().expect("backupPath one");
    let bak_two = res_two["backupPath"].as_str().expect("backupPath two");
    assert_ne!(
        bak_one, bak_two,
        "concurrent backups must not overwrite each other"
    );
    assert!(Path::new(bak_one).is_file());
    assert!(Path::new(bak_two).is_file());

    let final_claude: Value =
        serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
    assert_eq!(final_claude["theme"], "dark");
    assert_eq!(final_claude["mcpServers"]["base"]["command"], "echo");
    assert!(final_claude["mcpServers"]["one"]["command"].is_string());
    assert!(final_claude["mcpServers"]["two"]["command"].is_string());

    // 2. `--data-level raw --apply` prints Chinese security warning in both plain text and `--json`
    let raw_text_out = Command::new(ottok_bin())
        .args([
            "mcp",
            "setup",
            "--host",
            "claude-code",
            "--allow-dir",
            data_dir_str,
            "--data-level",
            "raw",
            "--apply",
        ])
        .env("HOME", &fake_home)
        .env("USERPROFILE", &fake_home)
        .output()
        .expect("failed to execute raw text apply");
    assert_eq!(
        raw_text_out.status.code(),
        Some(0),
        "raw text apply failed: {}",
        String::from_utf8_lossy(&raw_text_out.stderr)
    );
    let raw_stdout = String::from_utf8_lossy(&raw_text_out.stdout);
    assert!(
        raw_stdout.contains("警告:"),
        "expected Chinese warning line in plain-text apply output, got: {raw_stdout}"
    );
    assert!(
        raw_stdout.to_ascii_lowercase().contains("raw"),
        "expected raw mode mention in warning, got: {raw_stdout}"
    );

    let raw_json_out = Command::new(ottok_bin())
        .args([
            "mcp",
            "setup",
            "--host",
            "claude-code",
            "--allow-dir",
            data_dir_str,
            "--data-level",
            "raw",
            "--apply",
            "--json",
        ])
        .env("HOME", &fake_home)
        .env("USERPROFILE", &fake_home)
        .output()
        .expect("failed to execute raw json apply");
    assert_eq!(raw_json_out.status.code(), Some(0));
    let raw_json: Value = serde_json::from_slice(&raw_json_out.stdout).unwrap();
    let warnings = raw_json["warnings"]
        .as_array()
        .expect("warnings array expected in McpApplyResult JSON");
    assert!(
        !warnings.is_empty(),
        "expected non-empty warnings for --data-level raw --apply"
    );
    assert!(
        warnings[0]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .contains("raw"),
        "unexpected warning text: {:?}",
        warnings
    );

    // 3. Malformed configs (duplicate TOML target header & non-object JSON target server)
    //    must fail closed on both `--apply` and `uninstall --apply` without creating `.bak` or modifying bytes.
    let bad_home = root.path().join("bad_home");
    let bad_codex_dir = bad_home.join(".codex");
    fs::create_dir_all(&bad_codex_dir).unwrap();

    let dup_toml_path = bad_codex_dir.join("config.toml");
    let dup_toml_bytes =
        b"[mcp_servers.ottok]\ncommand = \"a\"\n\n[mcp_servers.ottok]\ncommand = \"b\"\n".to_vec();
    fs::write(&dup_toml_path, &dup_toml_bytes).unwrap();

    let bad_claude_path = bad_home.join(".claude.json");
    let bad_claude_bytes = br#"{"theme":"light","mcpServers":{"ottok":"not-an-object"}}"#.to_vec();
    fs::write(&bad_claude_path, &bad_claude_bytes).unwrap();

    let run_bad_home = |args: &[&str]| {
        Command::new(ottok_bin())
            .args(args)
            .env("HOME", &bad_home)
            .env("USERPROFILE", &bad_home)
            .output()
            .expect("failed to execute ottok in bad_home")
    };

    let has_bak_in = |dir: &Path| {
        fs::read_dir(dir).unwrap().any(|entry| {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            name.contains(".bak")
        })
    };

    // 3a. Duplicate TOML `[mcp_servers.ottok]`
    let out = run_bad_home(&[
        "mcp",
        "setup",
        "--host",
        "codex",
        "--allow-dir",
        data_dir_str,
        "--apply",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(fs::read(&dup_toml_path).unwrap(), dup_toml_bytes);
    assert!(!has_bak_in(&bad_codex_dir));

    let out = run_bad_home(&["mcp", "uninstall", "--host", "codex", "--apply"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(fs::read(&dup_toml_path).unwrap(), dup_toml_bytes);
    assert!(!has_bak_in(&bad_codex_dir));

    // 3b. Non-object JSON `mcpServers.ottok`
    let out = run_bad_home(&[
        "mcp",
        "setup",
        "--host",
        "claude-code",
        "--allow-dir",
        data_dir_str,
        "--apply",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(fs::read(&bad_claude_path).unwrap(), bad_claude_bytes);
    assert!(!has_bak_in(&bad_home));

    let out = run_bad_home(&["mcp", "uninstall", "--host", "claude-code", "--apply"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(fs::read(&bad_claude_path).unwrap(), bad_claude_bytes);
    assert!(!has_bak_in(&bad_home));

    // 4. Round-7 unified fail-closed regressions:
    //    - TOML `command = 123`
    //    - TOML `args = [123]`
    //    - Orphan TOML subtable `[mcp_servers.ottok.env]` without `[mcp_servers.ottok]`
    let round7_cases: [(&str, &[u8], bool); 3] = [
        (
            "toml_non_string_command",
            b"[mcp_servers.ottok]\ncommand = 123\nargs = [\"mcp\"]\n",
            false,
        ),
        (
            "toml_non_string_args",
            b"[mcp_servers.ottok]\ncommand = \"ottok\"\nargs = [123]\n",
            false,
        ),
        (
            "toml_orphan_subtable",
            b"[mcp_servers.ottok.env]\nFOO = \"bar\"\n",
            true,
        ),
    ];

    for (case_name, original_bytes, expect_configured) in round7_cases {
        let case_home = root.path().join(case_name);
        let case_codex_dir = case_home.join(".codex");
        fs::create_dir_all(&case_codex_dir).unwrap();
        let cfg_path = case_codex_dir.join("config.toml");
        fs::write(&cfg_path, original_bytes).unwrap();

        let run_case = |args: &[&str]| {
            Command::new(ottok_bin())
                .args(args)
                .env("HOME", &case_home)
                .env("USERPROFILE", &case_home)
                .output()
                .expect("failed to execute ottok in round7 case")
        };

        // uninstall dry-run (--json) must report expected configured state and non-null parseError
        let out_dry_json = run_case(&["mcp", "uninstall", "--host", "codex", "--json"]);
        assert_eq!(
            out_dry_json.status.code(),
            Some(0),
            "{case_name} uninstall dry-run --json failed: {}",
            String::from_utf8_lossy(&out_dry_json.stderr)
        );
        let dry_status: Value = serde_json::from_slice(&out_dry_json.stdout).unwrap();
        assert_eq!(
            dry_status["configured"], expect_configured,
            "{case_name} expected configured={expect_configured} in dry-run JSON: {dry_status}"
        );
        assert!(
            dry_status["parseError"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "{case_name} expected non-empty parseError in dry-run JSON: {dry_status}"
        );

        // uninstall dry-run (plain text) must surface parse_error guidance instead of "未配置"
        let out_dry_text = run_case(&["mcp", "uninstall", "--host", "codex"]);
        assert_eq!(out_dry_text.status.code(), Some(0));
        let dry_text = String::from_utf8_lossy(&out_dry_text.stdout);
        assert!(
            dry_text.contains("解析异常:"),
            "{case_name} expected 解析异常 in dry-run text: {dry_text}"
        );
        assert!(
            !dry_text.contains("未配置"),
            "{case_name} must not report 未配置: {dry_text}"
        );

        // setup --apply must fail closed (exit 2), no .bak, original bytes intact
        let out_apply = run_case(&[
            "mcp",
            "setup",
            "--host",
            "codex",
            "--allow-dir",
            data_dir_str,
            "--apply",
        ]);
        assert_eq!(
            out_apply.status.code(),
            Some(2),
            "{case_name} setup --apply must fail closed, stderr={}",
            String::from_utf8_lossy(&out_apply.stderr)
        );
        assert_eq!(fs::read(&cfg_path).unwrap(), original_bytes);
        assert!(!has_bak_in(&case_codex_dir));

        // uninstall --apply must fail closed (exit 2), no .bak, original bytes intact
        let out_uninstall = run_case(&["mcp", "uninstall", "--host", "codex", "--apply"]);
        assert_eq!(
            out_uninstall.status.code(),
            Some(2),
            "{case_name} uninstall --apply must fail closed, stderr={}",
            String::from_utf8_lossy(&out_uninstall.stderr)
        );
        assert_eq!(fs::read(&cfg_path).unwrap(), original_bytes);
        assert!(!has_bak_in(&case_codex_dir));
    }
}
