//! JSON 宿主配置（Claude Code / Antigravity / 通用 MCP）的无损 span 级合并与卸载引擎。
//! 先经 `serde_json` 完整校验 RFC 8259 合法性，再仅对 `mcpServers.<name>` 精确区间做字节级修补，
//! 彻底保留其余字段的任意精度大整数（不转科学计数法）、原始键顺序与排版格式。

use serde::de::IgnoredAny;
use serde_json::{Map, Value, json};

use crate::inspect::InspectError;

use super::types::ConfigInspection;

struct JsonMemberSpan {
    key: String,
    member_start: usize,
    val_start: usize,
    val_end: usize,
}

struct JsonObjectSpan {
    members: Vec<JsonMemberSpan>,
}

pub(super) fn render_json_snippet(
    server_name: &str,
    command: &str,
    args: &[String],
) -> Result<String, InspectError> {
    let mut servers = Map::new();
    servers.insert(
        server_name.to_string(),
        json!({
            "command": command,
            "args": args,
        }),
    );
    let mut root = Map::new();
    root.insert("mcpServers".to_string(), Value::Object(servers));
    serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|err| InspectError::InvalidOption(format!("生成 JSON 配置预览失败：{err}")))
}

struct ParsedJsonServer {
    command: Option<String>,
    args: Vec<String>,
}

pub(super) fn inspect_json_entry(content: &str, server_name: &str) -> ConfigInspection {
    match inspect_json_entry_inner(content, server_name) {
        Ok(Some(entry)) => ConfigInspection {
            configured: true,
            command: entry.command,
            args: entry.args,
            parse_error: None,
        },
        Ok(None) => ConfigInspection {
            configured: false,
            command: None,
            args: Vec::new(),
            parse_error: None,
        },
        Err(err) => ConfigInspection {
            configured: false,
            command: None,
            args: Vec::new(),
            parse_error: Some(err.to_string()),
        },
    }
}

fn inspect_json_entry_inner(
    content: &str,
    server_name: &str,
) -> Result<Option<ParsedJsonServer>, InspectError> {
    serde_json::from_str::<IgnoredAny>(content)
        .map_err(|err| InspectError::InvalidOption(format!("配置文件不是合法 JSON：{err}")))?;
    let root_start = skip_ws(content, 0);
    if content.as_bytes().get(root_start) != Some(&b'{') {
        return Err(InspectError::InvalidOption(
            "JSON 配置文件根节点必须是对象（{ ... }）".to_string(),
        ));
    }
    let root_obj = parse_json_object_members(content, root_start)?;
    let Some((_, ms)) = find_unique_member(&root_obj, "mcpServers", "根节点")? else {
        return Ok(None);
    };
    if content.as_bytes().get(ms.val_start) != Some(&b'{') {
        return Err(InspectError::InvalidOption(
            "配置字段 mcpServers 不是 JSON 对象".to_string(),
        ));
    }
    let servers_obj = parse_json_object_members(content, ms.val_start)?;
    let Some((_, target)) = find_unique_member(&servers_obj, server_name, "mcpServers")? else {
        return Ok(None);
    };
    let entry_val: Value = serde_json::from_str(&content[target.val_start..target.val_end])
        .map_err(|err| {
            InspectError::InvalidOption(format!("解析配置项 mcpServers.{server_name} 失败：{err}"))
        })?;
    let entry = entry_val.as_object().ok_or_else(|| {
        InspectError::InvalidOption(format!("配置项 mcpServers.{server_name} 不是 JSON 对象"))
    })?;
    let cmd = match entry.get("command") {
        None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            return Err(InspectError::InvalidOption(format!(
                "配置项 mcpServers.{server_name}.command 必须是字符串"
            )));
        }
    };
    let args = match entry.get("args") {
        None => Vec::new(),
        Some(Value::Array(items)) => {
            let mut parsed_args = Vec::with_capacity(items.len());
            for item in items {
                let Value::String(s) = item else {
                    return Err(InspectError::InvalidOption(format!(
                        "配置项 mcpServers.{server_name}.args 数组包含非字符串元素"
                    )));
                };
                parsed_args.push(s.clone());
            }
            parsed_args
        }
        Some(_) => {
            return Err(InspectError::InvalidOption(format!(
                "配置项 mcpServers.{server_name}.args 必须是字符串数组"
            )));
        }
    };
    Ok(Some(ParsedJsonServer { command: cmd, args }))
}

/// 局部 span 级无损合并 JSON：不重新序列化无关字段，完整保留任意精度数字、键序与其余配置。
pub(super) fn merge_json_config(
    existing: Option<&str>,
    server_name: &str,
    command: &str,
    args: &[String],
) -> Result<String, InspectError> {
    let Some(src) = existing else {
        let mut fresh = render_json_snippet(server_name, command, args)?;
        fresh.push('\n');
        return Ok(fresh);
    };

    validate_json_syntax(src, "拒绝写入")?;
    let root_start = skip_ws(src, 0);
    if src.as_bytes().get(root_start) != Some(&b'{') {
        return Err(InspectError::InvalidOption(
            "目标 JSON 配置文件根节点不是对象，拒绝覆盖".to_string(),
        ));
    }
    let root_obj = parse_json_object_members(src, root_start)?;
    let entry_pretty = render_server_entry_json(command, args)?;
    let key_json = serde_json::to_string(server_name)
        .map_err(|err| InspectError::InvalidOption(format!("序列化服务名失败：{err}")))?;

    let patched = match find_unique_member(&root_obj, "mcpServers", "根节点")? {
        None => {
            let entry_indented = indent_block(&entry_pretty, "    ");
            let servers_block = format!("{{\n    {key_json}: {entry_indented}\n  }}");
            if let Some(last) = root_obj.members.last() {
                let mut out = String::with_capacity(src.len() + servers_block.len() + 32);
                out.push_str(&src[..last.val_end]);
                out.push_str(",\n  \"mcpServers\": ");
                out.push_str(&servers_block);
                out.push_str(&src[last.val_end..]);
                out
            } else {
                format!("{{\n  \"mcpServers\": {servers_block}\n}}\n")
            }
        }
        Some((_, ms)) => {
            if src.as_bytes().get(ms.val_start) != Some(&b'{') {
                return Err(InspectError::InvalidOption(
                    "目标配置文件中的 mcpServers 字段不是 JSON 对象，拒绝覆盖".to_string(),
                ));
            }
            let servers_obj = parse_json_object_members(src, ms.val_start)?;
            let member_indent = detect_object_member_indent(src, &servers_obj, "    ");
            let entry_indented = indent_block(&entry_pretty, &member_indent);

            if let Some((_, target)) = find_unique_member(&servers_obj, server_name, "mcpServers")?
            {
                if src.as_bytes().get(target.val_start) != Some(&b'{') {
                    return Err(InspectError::InvalidOption(format!(
                        "目标配置文件中的 mcpServers.{server_name} 不是 JSON 对象，拒绝覆盖"
                    )));
                }
                let mut out = String::with_capacity(src.len() + entry_indented.len() + 16);
                out.push_str(&src[..target.val_start]);
                out.push_str(&entry_indented);
                out.push_str(&src[target.val_end..]);
                out
            } else if let Some(last) = servers_obj.members.last() {
                let mut out = String::with_capacity(src.len() + entry_indented.len() + 32);
                out.push_str(&src[..last.val_end]);
                out.push_str(",\n");
                out.push_str(&member_indent);
                out.push_str(&key_json);
                out.push_str(": ");
                out.push_str(&entry_indented);
                out.push_str(&src[last.val_end..]);
                out
            } else {
                let close_indent = detect_line_indent(src, ms.val_start);
                let inner_indent = format!("{close_indent}  ");
                let entry_for_empty = indent_block(&entry_pretty, &inner_indent);
                let mut out = String::with_capacity(src.len() + entry_for_empty.len() + 32);
                out.push_str(&src[..ms.val_start]);
                out.push_str("{\n");
                out.push_str(&inner_indent);
                out.push_str(&key_json);
                out.push_str(": ");
                out.push_str(&entry_for_empty);
                out.push('\n');
                out.push_str(&close_indent);
                out.push('}');
                out.push_str(&src[ms.val_end..]);
                out
            }
        }
    };

    let final_text = ensure_trailing_newline(patched);
    validate_json_syntax(&final_text, "内部校验失败")?;
    Ok(final_text)
}

/// 局部 span 级无损卸载 JSON：仅摘除 `mcpServers.<name>`，其余所有字段与任意精度数字原样保留。
pub(super) fn remove_json_config(
    existing: &str,
    server_name: &str,
) -> Result<(bool, String), InspectError> {
    validate_json_syntax(existing, "拒绝修改")?;
    let root_start = skip_ws(existing, 0);
    if existing.as_bytes().get(root_start) != Some(&b'{') {
        return Err(InspectError::InvalidOption(
            "目标 JSON 配置文件根节点不是对象，拒绝修改".to_string(),
        ));
    }
    let root_obj = parse_json_object_members(existing, root_start)?;
    let Some((_, ms)) = find_unique_member(&root_obj, "mcpServers", "根节点")? else {
        return Ok((false, existing.to_string()));
    };
    if existing.as_bytes().get(ms.val_start) != Some(&b'{') {
        return Err(InspectError::InvalidOption(
            "目标配置文件中的 mcpServers 字段不是 JSON 对象，拒绝修改".to_string(),
        ));
    }
    let servers_obj = parse_json_object_members(existing, ms.val_start)?;
    let Some((target_idx, target)) = find_unique_member(&servers_obj, server_name, "mcpServers")?
    else {
        return Ok((false, existing.to_string()));
    };
    if existing.as_bytes().get(target.val_start) != Some(&b'{') {
        return Err(InspectError::InvalidOption(format!(
            "目标配置文件中的 mcpServers.{server_name} 不是 JSON 对象，拒绝修改"
        )));
    }

    let patched = if servers_obj.members.len() == 1 {
        let mut out = String::with_capacity(existing.len());
        out.push_str(&existing[..ms.val_start]);
        out.push_str("{}");
        out.push_str(&existing[ms.val_end..]);
        out
    } else if target_idx + 1 < servers_obj.members.len() {
        let target = &servers_obj.members[target_idx];
        let next = &servers_obj.members[target_idx + 1];
        let mut out = String::with_capacity(existing.len());
        out.push_str(&existing[..target.member_start]);
        out.push_str(&existing[next.member_start..]);
        out
    } else {
        let prev = &servers_obj.members[target_idx - 1];
        let target = &servers_obj.members[target_idx];
        let mut out = String::with_capacity(existing.len());
        out.push_str(&existing[..prev.val_end]);
        out.push_str(&existing[target.val_end..]);
        out
    };

    let final_text = ensure_trailing_newline(patched);
    validate_json_syntax(&final_text, "内部校验失败")?;
    Ok((true, final_text))
}

fn validate_json_syntax(src: &str, action_desc: &str) -> Result<(), InspectError> {
    serde_json::from_str::<IgnoredAny>(src).map_err(|err| {
        InspectError::InvalidOption(format!(
            "目标 JSON 配置文件格式无效，为避免覆盖损坏已有数据已{action_desc}：{err}"
        ))
    })?;
    Ok(())
}

fn render_server_entry_json(command: &str, args: &[String]) -> Result<String, InspectError> {
    serde_json::to_string_pretty(&json!({
        "command": command,
        "args": args,
    }))
    .map_err(|err| InspectError::InvalidOption(format!("序列化 MCP 服务条目失败：{err}")))
}

fn find_unique_member<'a>(
    obj: &'a JsonObjectSpan,
    key: &str,
    scope_label: &str,
) -> Result<Option<(usize, &'a JsonMemberSpan)>, InspectError> {
    let mut matches = obj.members.iter().enumerate().filter(|(_, m)| m.key == key);
    let Some(first) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(InspectError::InvalidOption(format!(
            "检测到重复的 JSON 键 \"{key}\"（位于 {scope_label}），为避免残留幽灵条目已拒绝自动解析或修改，请先手动去重后重试"
        )));
    }
    Ok(Some(first))
}

fn indent_block(block: &str, indent: &str) -> String {
    let mut lines = block.lines();
    let Some(first) = lines.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(block.len() + indent.len() * 4);
    out.push_str(first);
    for line in lines {
        out.push('\n');
        out.push_str(indent);
        out.push_str(line);
    }
    out
}

fn detect_line_indent(src: &str, pos: usize) -> String {
    let prefix = &src[..pos];
    let line_start = prefix.rfind('\n').map_or(0, |idx| idx + 1);
    src[line_start..pos]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn detect_object_member_indent(src: &str, obj: &JsonObjectSpan, default_indent: &str) -> String {
    let Some(first) = obj.members.first() else {
        return default_indent.to_string();
    };
    let indent = detect_line_indent(src, first.member_start);
    if indent.is_empty() {
        default_indent.to_string()
    } else {
        indent
    }
}

fn ensure_trailing_newline(mut text: String) -> String {
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

fn skip_ws(src: &str, mut pos: usize) -> usize {
    let bytes = src.as_bytes();
    while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t' | b'\r' | b'\n') {
        pos += 1;
    }
    pos
}

fn scan_json_string_end(src: &str, start: usize) -> Result<usize, InspectError> {
    let bytes = src.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return Err(InspectError::InvalidOption(
            "期望 JSON 字符串起始双引号".to_string(),
        ));
    }
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Ok(i + 1),
            _ => i += 1,
        }
    }
    Err(InspectError::InvalidOption("JSON 字符串未闭合".to_string()))
}

fn scan_json_value_end(src: &str, start: usize) -> Result<usize, InspectError> {
    let bytes = src.as_bytes();
    let first = *bytes
        .get(start)
        .ok_or_else(|| InspectError::InvalidOption("JSON 值意外结束".to_string()))?;
    match first {
        b'"' => scan_json_string_end(src, start),
        b'{' | b'[' => {
            let mut i = start;
            let mut depth = 0usize;
            while i < bytes.len() {
                match bytes[i] {
                    b'"' => i = scan_json_string_end(src, i)?,
                    b'{' | b'[' => {
                        depth += 1;
                        i += 1;
                    }
                    b'}' | b']' => {
                        depth = depth.saturating_sub(1);
                        i += 1;
                        if depth == 0 {
                            return Ok(i);
                        }
                    }
                    _ => i += 1,
                }
            }
            Err(InspectError::InvalidOption(
                "JSON 复合结构未闭合".to_string(),
            ))
        }
        _ => {
            let mut i = start;
            while i < bytes.len()
                && !matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']')
            {
                i += 1;
            }
            Ok(i)
        }
    }
}

fn parse_json_object_members(src: &str, obj_start: usize) -> Result<JsonObjectSpan, InspectError> {
    let bytes = src.as_bytes();
    if bytes.get(obj_start) != Some(&b'{') {
        return Err(InspectError::InvalidOption(
            "期望 JSON 对象起始花括号".to_string(),
        ));
    }
    let mut members = Vec::new();
    let mut i = skip_ws(src, obj_start + 1);
    if bytes.get(i) == Some(&b'}') {
        return Ok(JsonObjectSpan { members });
    }

    loop {
        let member_start = i;
        let key_end = scan_json_string_end(src, member_start)?;
        let key: String = serde_json::from_str(&src[member_start..key_end])
            .map_err(|err| InspectError::InvalidOption(format!("解析 JSON 对象键名失败：{err}")))?;
        i = skip_ws(src, key_end);
        if bytes.get(i) != Some(&b':') {
            return Err(InspectError::InvalidOption(
                "JSON 对象成员缺少冒号分隔符".to_string(),
            ));
        }
        let val_start = skip_ws(src, i + 1);
        let val_end = scan_json_value_end(src, val_start)?;
        members.push(JsonMemberSpan {
            key,
            member_start,
            val_start,
            val_end,
        });
        i = skip_ws(src, val_end);
        match bytes.get(i) {
            Some(&b',') => {
                i = skip_ws(src, i + 1);
            }
            Some(&b'}') => return Ok(JsonObjectSpan { members }),
            _ => {
                return Err(InspectError::InvalidOption(
                    "JSON 对象成员分隔符非法".to_string(),
                ));
            }
        }
    }
}
