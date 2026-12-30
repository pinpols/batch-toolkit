//! Codex `config.toml` 零依赖安全解析、无损合并与卸载引擎。
//! 支持跨行多行字符串与嵌套数组深度追踪、注释与兄弟服务无损保留、Windows 路径转义、
//! 以及对顶层/子表内联表与重复目标表头的 fail-closed 拦截。

use crate::inspect::InspectError;

use super::types::ConfigInspection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TomlMultilineState {
    None,
    BasicTriple,
    LiteralTriple,
}

#[derive(Debug, Clone)]
struct TomlSection {
    header_path: Option<Vec<String>>,
    is_array_table: bool,
    lines: Vec<String>,
}

pub(super) fn render_toml_section(server_name: &str, command: &str, args: &[String]) -> String {
    let escaped_cmd = escape_toml_basic_string(command);
    let escaped_args: Vec<String> = args.iter().map(|a| escape_toml_basic_string(a)).collect();
    format!(
        "[mcp_servers.{server_name}]\ncommand = {escaped_cmd}\nargs = [{}]",
        escaped_args.join(", ")
    )
}

pub(super) fn inspect_toml_entry(content: &str, server_name: &str) -> ConfigInspection {
    let sections = match split_toml_sections(content) {
        Ok(secs) => secs,
        Err(err) => {
            return ConfigInspection {
                configured: false,
                command: None,
                args: Vec::new(),
                parse_error: Some(err.to_string()),
            };
        }
    };
    if let Err(err) = reject_toml_inline_table_conflict(&sections, server_name)
        .and_then(|()| reject_duplicate_target_toml_sections(&sections, server_name))
    {
        return ConfigInspection {
            configured: false,
            command: None,
            args: Vec::new(),
            parse_error: Some(err.to_string()),
        };
    }

    let main_section = sections.iter().find(|sec| {
        matches!(
            sec.header_path.as_deref(),
            Some([first, second]) if first == "mcp_servers" && second == server_name
        )
    });
    let has_subtable = sections.iter().any(|sec| {
        matches!(
            sec.header_path.as_deref(),
            Some([first, second, _, ..]) if first == "mcp_servers" && second == server_name
        )
    });

    let Some(section) = main_section else {
        if has_subtable {
            return ConfigInspection {
                configured: true,
                command: None,
                args: Vec::new(),
                parse_error: Some(format!(
                    "检测到残留子表 [mcp_servers.{server_name}.*]，但缺少主表 [mcp_servers.{server_name}]；请先手动核对或清理后再操作"
                )),
            };
        }
        return ConfigInspection {
            configured: false,
            command: None,
            args: Vec::new(),
            parse_error: None,
        };
    };

    match parse_toml_server_fields(section, server_name) {
        Ok((command, args)) => ConfigInspection {
            configured: true,
            command,
            args,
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

fn parse_toml_server_fields(
    section: &TomlSection,
    server_name: &str,
) -> Result<(Option<String>, Vec<String>), InspectError> {
    let mut command: Option<String> = None;
    let mut args: Vec<String> = Vec::new();
    let mut state = TomlMultilineState::None;
    let mut pending_args_buf: Option<String> = None;

    for line in section.lines.iter().skip(1) {
        let was_top_level = state == TomlMultilineState::None;
        let code = strip_toml_comment_and_advance(line, &mut state);
        if !was_top_level {
            continue;
        }
        if let Some(ref mut buf) = pending_args_buf {
            buf.push(' ');
            buf.push_str(code.trim());
            if has_closing_array_bracket(buf) {
                args = parse_toml_string_array(buf)?;
                pending_args_buf = None;
            }
            continue;
        }
        let Some((lhs, rhs)) = split_toml_key_value(&code) else {
            continue;
        };
        match lhs {
            "command" => {
                command = Some(parse_toml_string_value(rhs)?);
            }
            "args" => {
                if !rhs.trim_start().starts_with('[') || has_closing_array_bracket(rhs) {
                    args = parse_toml_string_array(rhs)?;
                } else {
                    pending_args_buf = Some(rhs.to_string());
                }
            }
            _ => {}
        }
    }

    if pending_args_buf.is_some() {
        return Err(InspectError::InvalidOption(format!(
            "[mcp_servers.{server_name}] 中的 args 数组未闭合"
        )));
    }

    Ok((command, args))
}

pub(super) fn merge_toml_config(
    existing: Option<&str>,
    server_name: &str,
    command: &str,
    args: &[String],
) -> Result<String, InspectError> {
    let rendered_section = render_toml_section(server_name, command, args);
    let Some(raw) = existing else {
        return Ok(format!("{rendered_section}\n"));
    };
    if raw.trim().is_empty() {
        return Ok(format!("{rendered_section}\n"));
    }

    let line_ending = detect_line_ending(raw);
    let sections = split_toml_sections(raw)?;
    reject_toml_inline_table_conflict(&sections, server_name)?;
    reject_duplicate_target_toml_sections(&sections, server_name)?;

    let new_lines: Vec<String> = rendered_section.lines().map(ToOwned::to_owned).collect();
    let mut output_lines: Vec<String> = Vec::new();
    let mut replaced = false;

    for (idx, sec) in sections.iter().enumerate() {
        let has_next = idx + 1 < sections.len();
        if is_target_mcp_section(sec.header_path.as_deref(), server_name) {
            let preserved_comments =
                extract_trailing_comments_for_next_section(&sec.lines, has_next);
            if !replaced {
                if !output_lines.is_empty()
                    && output_lines.last().is_some_and(|l| !l.trim().is_empty())
                {
                    output_lines.push(String::new());
                }
                output_lines.extend(new_lines.clone());
                replaced = true;
            }
            if !preserved_comments.is_empty() {
                if output_lines.last().is_some_and(|l| !l.trim().is_empty())
                    && preserved_comments
                        .first()
                        .is_some_and(|l| !l.trim().is_empty())
                {
                    output_lines.push(String::new());
                }
                output_lines.extend(preserved_comments);
            }
        } else {
            if !output_lines.is_empty()
                && sec.header_path.is_some()
                && output_lines.last().is_some_and(|l| !l.trim().is_empty())
            {
                output_lines.push(String::new());
            }
            output_lines.extend(sec.lines.clone());
        }
    }

    if !replaced {
        while output_lines.last().is_some_and(|l| l.trim().is_empty()) {
            output_lines.pop();
        }
        if !output_lines.is_empty() {
            output_lines.push(String::new());
        }
        output_lines.extend(new_lines);
    }

    let mut joined = output_lines.join(line_ending);
    joined.push_str(line_ending);
    Ok(joined)
}

pub(super) fn remove_toml_config(
    existing: &str,
    server_name: &str,
) -> Result<(bool, String), InspectError> {
    let sections = split_toml_sections(existing)?;
    reject_toml_inline_table_conflict(&sections, server_name)?;
    reject_duplicate_target_toml_sections(&sections, server_name)?;

    let has_target = sections
        .iter()
        .any(|s| is_target_mcp_section(s.header_path.as_deref(), server_name));
    if !has_target {
        return Ok((false, existing.to_string()));
    }

    let line_ending = detect_line_ending(existing);
    let mut output_lines: Vec<String> = Vec::new();

    for (idx, sec) in sections.iter().enumerate() {
        let has_next = idx + 1 < sections.len();
        if is_target_mcp_section(sec.header_path.as_deref(), server_name) {
            let preserved_comments =
                extract_trailing_comments_for_next_section(&sec.lines, has_next);
            if !preserved_comments.is_empty() {
                if !output_lines.is_empty()
                    && output_lines.last().is_some_and(|l| !l.trim().is_empty())
                    && preserved_comments
                        .first()
                        .is_some_and(|l| !l.trim().is_empty())
                {
                    output_lines.push(String::new());
                }
                output_lines.extend(preserved_comments);
            }
        } else {
            if !output_lines.is_empty()
                && sec.header_path.is_some()
                && output_lines.last().is_some_and(|l| !l.trim().is_empty())
                && !output_lines
                    .last()
                    .is_some_and(|l| l.trim_start().starts_with('#'))
            {
                output_lines.push(String::new());
            }
            output_lines.extend(sec.lines.clone());
        }
    }

    while output_lines.first().is_some_and(|l| l.trim().is_empty()) {
        output_lines.remove(0);
    }
    while output_lines.last().is_some_and(|l| l.trim().is_empty()) {
        output_lines.pop();
    }

    if output_lines.is_empty() {
        return Ok((true, String::new()));
    }
    let mut joined = output_lines.join(line_ending);
    joined.push_str(line_ending);
    Ok((true, joined))
}

fn escape_toml_basic_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{0008}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{000C}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c == '\u{007F}' => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn strip_toml_comment_and_advance(line: &str, state: &mut TomlMultilineState) -> String {
    scan_toml_line(line, state, None)
}

/// 扫描 TOML 单行：剥离引号外 `#` 注释、推进跨行多行字符串状态机，并可选统计引号/注释外的方括号嵌套深度。
fn scan_toml_line(
    line: &str,
    state: &mut TomlMultilineState,
    mut bracket_depth: Option<&mut usize>,
) -> String {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_single_basic = false;
    let mut in_single_literal = false;
    let mut code_end = bytes.len();

    while i < bytes.len() {
        match *state {
            TomlMultilineState::BasicTriple => {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if i + 2 < bytes.len() && &bytes[i..i + 3] == b"\"\"\"" {
                    *state = TomlMultilineState::None;
                    i += 3;
                    continue;
                }
                i += 1;
            }
            TomlMultilineState::LiteralTriple => {
                if i + 2 < bytes.len() && &bytes[i..i + 3] == b"'''" {
                    *state = TomlMultilineState::None;
                    i += 3;
                    continue;
                }
                i += 1;
            }
            TomlMultilineState::None => {
                if in_single_basic {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        in_single_basic = false;
                    }
                    i += 1;
                    continue;
                }
                if in_single_literal {
                    if bytes[i] == b'\'' {
                        in_single_literal = false;
                    }
                    i += 1;
                    continue;
                }
                if bytes[i] == b'#' {
                    code_end = i;
                    break;
                }
                if i + 2 < bytes.len() && &bytes[i..i + 3] == b"\"\"\"" {
                    *state = TomlMultilineState::BasicTriple;
                    i += 3;
                    continue;
                }
                if i + 2 < bytes.len() && &bytes[i..i + 3] == b"'''" {
                    *state = TomlMultilineState::LiteralTriple;
                    i += 3;
                    continue;
                }
                match bytes[i] {
                    b'"' => in_single_basic = true,
                    b'\'' => in_single_literal = true,
                    b'[' => {
                        if let Some(depth) = bracket_depth.as_deref_mut() {
                            *depth = depth.saturating_add(1);
                        }
                    }
                    b']' => {
                        if let Some(depth) = bracket_depth.as_deref_mut() {
                            *depth = depth.saturating_sub(1);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
        }
    }

    line[..code_end].to_string()
}

fn parse_toml_table_header(
    code_without_comment: &str,
) -> Result<Option<(Vec<String>, bool)>, InspectError> {
    let trimmed = code_without_comment.trim();
    if !trimmed.starts_with('[') {
        return Ok(None);
    }
    let (inner, is_array) = if let Some(rest) = trimmed.strip_prefix("[[") {
        let body = rest.strip_suffix("]]").ok_or_else(|| {
            InspectError::InvalidOption(format!("TOML 数组表头语法不完整：{trimmed}"))
        })?;
        (body, true)
    } else {
        let body = trimmed
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .ok_or_else(|| {
                InspectError::InvalidOption(format!("TOML 表头语法不完整：{trimmed}"))
            })?;
        (body, false)
    };
    let segments = parse_toml_dotted_key(inner)?;
    if segments.is_empty() {
        return Err(InspectError::InvalidOption(format!(
            "TOML 表头不能为空：{trimmed}"
        )));
    }
    Ok(Some((segments, is_array)))
}

fn parse_toml_dotted_key(input: &str) -> Result<Vec<String>, InspectError> {
    let mut segments = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let seg = if bytes[i] == b'"' {
            let (val, next) = parse_toml_basic_string_at(input, i)?;
            i = next;
            val
        } else if bytes[i] == b'\'' {
            let (val, next) = parse_toml_literal_string_at(input, i)?;
            i = next;
            val
        } else {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
            {
                i += 1;
            }
            if i == start {
                return Err(InspectError::InvalidOption(format!(
                    "无法解析 TOML 键片段：{input}"
                )));
            }
            input[start..i].to_string()
        };
        segments.push(seg);

        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] != b'.' {
            return Err(InspectError::InvalidOption(format!(
                "TOML 点分键存在非法分隔符：{input}"
            )));
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(InspectError::InvalidOption(format!(
                "TOML 点分键不能以 '.' 结尾：{input}"
            )));
        }
    }

    Ok(segments)
}

fn parse_toml_basic_string_at(input: &str, start: usize) -> Result<(String, usize), InspectError> {
    let bytes = input.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return Err(InspectError::InvalidOption(
            "期望 TOML 双引号字符串起始引号".to_string(),
        ));
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < bytes.len() {
        let ch = input[i..]
            .chars()
            .next()
            .ok_or_else(|| InspectError::InvalidOption("TOML 字符串提前结束".to_string()))?;
        if ch == '"' {
            return Ok((out, i + 1));
        }
        if ch == '\\' {
            let (decoded, next) = decode_toml_escape(input, i + 1)?;
            out.push(decoded);
            i = next;
        } else {
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Err(InspectError::InvalidOption(
        "TOML 双引号字符串未闭合".to_string(),
    ))
}

fn decode_toml_escape(input: &str, pos: usize) -> Result<(char, usize), InspectError> {
    let ch = input
        .get(pos..)
        .and_then(|s| s.chars().next())
        .ok_or_else(|| InspectError::InvalidOption("TOML 转义序列不完整".to_string()))?;
    let next = pos + ch.len_utf8();
    match ch {
        'b' => Ok(('\u{0008}', next)),
        't' => Ok(('\t', next)),
        'n' => Ok(('\n', next)),
        'f' => Ok(('\u{000C}', next)),
        'r' => Ok(('\r', next)),
        '"' => Ok(('"', next)),
        '\\' => Ok(('\\', next)),
        'u' => parse_toml_unicode_escape(input, next, 4),
        'U' => parse_toml_unicode_escape(input, next, 8),
        other => Err(InspectError::InvalidOption(format!(
            "不支持的 TOML 转义字符 '\\{other}'"
        ))),
    }
}

fn parse_toml_unicode_escape(
    input: &str,
    pos: usize,
    hex_len: usize,
) -> Result<(char, usize), InspectError> {
    let end = pos.saturating_add(hex_len);
    let hex = input
        .get(pos..end)
        .ok_or_else(|| InspectError::InvalidOption("TOML Unicode 转义长度不足".to_string()))?;
    let code = u32::from_str_radix(hex, 16)
        .map_err(|_| InspectError::InvalidOption(format!("无效的 TOML Unicode 转义：{hex}")))?;
    let ch = char::from_u32(code)
        .ok_or_else(|| InspectError::InvalidOption(format!("无效的 Unicode 码点：U+{hex}")))?;
    Ok((ch, end))
}

fn parse_toml_literal_string_at(
    input: &str,
    start: usize,
) -> Result<(String, usize), InspectError> {
    let bytes = input.as_bytes();
    if bytes.get(start) != Some(&b'\'') {
        return Err(InspectError::InvalidOption(
            "期望 TOML 单引号字符串起始引号".to_string(),
        ));
    }
    let rest = &input[start + 1..];
    let Some(rel_end) = rest.find('\'') else {
        return Err(InspectError::InvalidOption(
            "TOML 单引号字符串未闭合".to_string(),
        ));
    };
    Ok((rest[..rel_end].to_string(), start + 1 + rel_end + 1))
}

fn split_toml_key_value(code: &str) -> Option<(&str, &str)> {
    let bytes = code.as_bytes();
    let mut in_basic = false;
    let mut in_literal = false;
    let mut i = 0;
    while i < bytes.len() {
        if in_basic {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_basic = false;
            }
            i += 1;
            continue;
        }
        if in_literal {
            if bytes[i] == b'\'' {
                in_literal = false;
            }
            i += 1;
            continue;
        }
        match bytes[i] {
            b'"' => in_basic = true,
            b'\'' => in_literal = true,
            b'=' => return Some((code[..i].trim(), code[i + 1..].trim())),
            _ => {}
        }
        i += 1;
    }
    None
}

fn split_toml_sections(content: &str) -> Result<Vec<TomlSection>, InspectError> {
    let mut sections = vec![TomlSection {
        header_path: None,
        is_array_table: false,
        lines: Vec::new(),
    }];
    let mut state = TomlMultilineState::None;
    let mut bracket_depth = 0usize;

    for raw_line in content.lines() {
        let was_top_level = state == TomlMultilineState::None && bracket_depth == 0;
        if was_top_level {
            let mut probe_state = state;
            let code = strip_toml_comment_and_advance(raw_line, &mut probe_state);
            if probe_state == TomlMultilineState::None {
                if let Some((segs, is_array)) = parse_toml_table_header(&code)? {
                    sections.push(TomlSection {
                        header_path: Some(segs),
                        is_array_table: is_array,
                        lines: vec![raw_line.to_string()],
                    });
                    continue;
                }
            }
        }
        let _ = scan_toml_line(raw_line, &mut state, Some(&mut bracket_depth));
        if let Some(last) = sections.last_mut() {
            last.lines.push(raw_line.to_string());
        }
    }

    if state != TomlMultilineState::None {
        return Err(InspectError::InvalidOption(
            "TOML 配置文件存在未闭合的多行字符串，拒绝覆盖".to_string(),
        ));
    }
    if bracket_depth != 0 {
        return Err(InspectError::InvalidOption(
            "TOML 配置文件存在未闭合的数组括号，拒绝覆盖".to_string(),
        ));
    }

    Ok(sections)
}

fn is_target_mcp_section(header_path: Option<&[String]>, server_name: &str) -> bool {
    matches!(
        header_path,
        Some([first, second, ..]) if first == "mcp_servers" && second == server_name
    )
}

fn reject_duplicate_target_toml_sections(
    sections: &[TomlSection],
    server_name: &str,
) -> Result<(), InspectError> {
    let count = sections
        .iter()
        .filter(|sec| {
            matches!(
                sec.header_path.as_deref(),
                Some([first, second]) if first == "mcp_servers" && second == server_name
            )
        })
        .count();
    if count > 1 {
        return Err(InspectError::InvalidOption(format!(
            "检测到重复的 TOML 表头 [mcp_servers.{server_name}]，为避免误改或覆盖配置已拒绝自动修改，请先手动去重修正 config.toml"
        )));
    }
    Ok(())
}

fn reject_toml_inline_table_conflict(
    sections: &[TomlSection],
    server_name: &str,
) -> Result<(), InspectError> {
    for section in sections {
        let base = section.header_path.as_deref().unwrap_or(&[]);
        if section.is_array_table && is_target_mcp_section(Some(base), server_name) {
            return Err(InspectError::InvalidOption(format!(
                "检测到非法数组表写法 [[mcp_servers.{server_name}]]，请先手动修正 Codex config.toml 后重试"
            )));
        }
        let mut state = TomlMultilineState::None;
        let mut bracket_depth = 0usize;
        let start_idx = usize::from(section.header_path.is_some());
        for line in section.lines.iter().skip(start_idx) {
            let was_top_level = state == TomlMultilineState::None && bracket_depth == 0;
            let code = scan_toml_line(line, &mut state, Some(&mut bracket_depth));
            if !was_top_level {
                continue;
            }
            let Some((lhs, rhs)) = split_toml_key_value(&code) else {
                continue;
            };
            let Ok(lhs_segs) = parse_toml_dotted_key(lhs) else {
                continue;
            };
            let mut full = Vec::with_capacity(base.len() + lhs_segs.len());
            full.extend(base.iter().cloned());
            full.extend(lhs_segs);

            if full.len() >= 2 && full[0] == "mcp_servers" && full[1] == server_name {
                let is_inline = rhs.starts_with('{');
                if is_inline || base.len() < 2 {
                    return Err(InspectError::InvalidOption(format!(
                        "检测到 Codex 配置中存在内联表或嵌套键写法（mcp_servers.{server_name}），为避免破坏复杂配置已拒绝自动修改，请手动清理或改为标准 [mcp_servers.{server_name}] 表后重试"
                    )));
                }
            }
            if full.len() == 1 && full[0] == "mcp_servers" && rhs.starts_with('{') {
                return Err(InspectError::InvalidOption(format!(
                    "检测到 Codex 配置使用顶层内联表 mcp_servers = {{ ... }}，TOML 1.0 禁止向已声明内联表追加 [mcp_servers.{server_name}]，请先手动改为标准表格式后重试"
                )));
            }
        }
    }
    Ok(())
}

fn extract_trailing_comments_for_next_section(
    lines: &[String],
    has_next_section: bool,
) -> Vec<String> {
    if !has_next_section || lines.len() <= 1 {
        return Vec::new();
    }
    let mut idx = lines.len();
    while idx > 1 {
        let trimmed = lines[idx - 1].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx -= 1;
        } else {
            break;
        }
    }
    let trailing = &lines[idx..];
    if trailing.iter().any(|l| l.trim_start().starts_with('#')) {
        trailing.to_vec()
    } else {
        Vec::new()
    }
}

fn detect_line_ending(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn parse_toml_string_value(raw: &str) -> Result<String, InspectError> {
    let trimmed = raw.trim();
    if trimmed.starts_with('"') {
        let (val, next) = parse_toml_basic_string_at(trimmed, 0)?;
        if !trimmed[next..].trim().is_empty() {
            return Err(InspectError::InvalidOption(format!(
                "TOML 字符串值后存在多余字符：{trimmed}"
            )));
        }
        Ok(val)
    } else if trimmed.starts_with('\'') {
        let (val, next) = parse_toml_literal_string_at(trimmed, 0)?;
        if !trimmed[next..].trim().is_empty() {
            return Err(InspectError::InvalidOption(format!(
                "TOML 字符串值后存在多余字符：{trimmed}"
            )));
        }
        Ok(val)
    } else {
        Err(InspectError::InvalidOption(format!(
            "期望 TOML 字符串值，实际为：{trimmed}"
        )))
    }
}

fn has_closing_array_bracket(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut i = 0;
    let mut in_basic = false;
    let mut in_literal = false;
    let mut depth = 0usize;

    while i < bytes.len() {
        if in_basic {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_basic = false;
            }
            i += 1;
            continue;
        }
        if in_literal {
            if bytes[i] == b'\'' {
                in_literal = false;
            }
            i += 1;
            continue;
        }
        match bytes[i] {
            b'"' => in_basic = true,
            b'\'' => in_literal = true,
            b'[' => depth += 1,
            b']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    return true;
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn parse_toml_string_array(raw: &str) -> Result<Vec<String>, InspectError> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('[') {
        return Err(InspectError::InvalidOption(format!(
            "期望 TOML 数组以 '[' 开头：{trimmed}"
        )));
    }
    let bytes = trimmed.as_bytes();
    let mut i = 1;
    let mut items = Vec::new();

    loop {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(InspectError::InvalidOption("TOML 数组未闭合".to_string()));
        }
        if bytes[i] == b']' {
            return Ok(items);
        }
        let (item, next) = if bytes[i] == b'"' {
            parse_toml_basic_string_at(trimmed, i)?
        } else if bytes[i] == b'\'' {
            parse_toml_literal_string_at(trimmed, i)?
        } else {
            return Err(InspectError::InvalidOption(format!(
                "TOML args 数组包含非字符串元素：{trimmed}"
            )));
        };
        items.push(item);
        i = next;
    }
}
