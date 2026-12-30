//! 宿主配置路径解析、项目级路径边界校验、服务名校验与参数构造。
//! 严格保留文件系统原始路径（禁止对路径调用 `.trim()`），并对项目级配置逐级拒绝符号链接越界。

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::inspect::InspectError;
use crate::tool_registry::DataAccessLevel;

use super::types::{McpConfigScope, McpHost};
use super::DEFAULT_MCP_SERVER_NAME;

/// 解析当前操作系统用户主目录（优先 `HOME`，回退 `USERPROFILE` / `HOMEDRIVE+HOMEPATH`）。
pub fn resolve_user_home_dir() -> Result<PathBuf, InspectError> {
    if let Some(home) = std::env::var_os("HOME") {
        if !home.is_empty() {
            return Ok(PathBuf::from(home));
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        if !profile.is_empty() {
            return Ok(PathBuf::from(profile));
        }
    }
    if let (Some(drive), Some(path)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH"))
    {
        if !drive.is_empty() && !path.is_empty() {
            let mut combined = PathBuf::from(drive);
            combined.push(path);
            return Ok(combined);
        }
    }
    Err(InspectError::InvalidOption(
        "无法解析当前用户主目录（未检测到 HOME 或 USERPROFILE 环境变量）".to_string(),
    ))
}

/// 严格校验 MCP 服务名称（`^[A-Za-z0-9_-]{1,64}$`），`None` 时返回默认 `"ottok"`。
pub fn validate_server_name(server_name: Option<&str>) -> Result<String, InspectError> {
    let Some(raw) = server_name else {
        return Ok(DEFAULT_MCP_SERVER_NAME.to_string());
    };
    if raw.is_empty() || raw.len() > 64 {
        return Err(InspectError::InvalidOption(format!(
            "无效的 MCP 服务名称 '{raw}'：长度必须在 1~64 之间，且仅允许字母、数字、下划线与连字符"
        )));
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(InspectError::InvalidOption(format!(
            "无效的 MCP 服务名称 '{raw}'：仅允许 ^[A-Za-z0-9_-]{{1,64}}$"
        )));
    }
    Ok(raw.to_string())
}

/// 根据宿主、作用域、显式 `home_dir` 与可选 `project_dir` 计算配置文件绝对路径。
/// - 对无固定配置文件的 `GenericJson` 返回明确错误，提示直接复制 JSON 片段；
/// - 对 `Project` 作用域强制规范化 `project_dir`、逐级拒绝从 `project_dir` 到目标文件的任何符号链接组件，
///   并校验规范化父目录严格位于 `canonical_project_dir` 内部。
pub fn resolve_host_config_path(
    host: McpHost,
    scope: McpConfigScope,
    home_dir: &Path,
    project_dir: Option<&Path>,
) -> Result<PathBuf, InspectError> {
    if host == McpHost::GenericJson {
        if scope == McpConfigScope::Project {
            return Err(InspectError::InvalidOption(format!(
                "{} 不支持项目级（project）MCP 配置，请改用用户级（user）作用域",
                host.display_name()
            )));
        }
        return Err(InspectError::InvalidOption(format!(
            "{} 无固定配置文件路径，请直接复制生成的 JSON 配置片段并粘贴到目标 MCP 客户端（如 Cherry Studio / Cline / Claude Desktop）",
            host.display_name()
        )));
    }

    match scope {
        McpConfigScope::User => {
            if home_dir.as_os_str().is_empty() {
                return Err(InspectError::InvalidOption(
                    "用户主目录路径不能为空".to_string(),
                ));
            }
            Ok(match host {
                McpHost::ClaudeCode => home_dir.join(".claude.json"),
                McpHost::Codex => home_dir.join(".codex").join("config.toml"),
                McpHost::Antigravity => home_dir
                    .join(".gemini")
                    .join("config")
                    .join("mcp_config.json"),
                McpHost::GenericJson => unreachable!(),
            })
        }
        McpConfigScope::Project => {
            if !host.supports_project_scope() {
                return Err(InspectError::InvalidOption(format!(
                    "{} 不支持项目级（project）MCP 配置，请改用用户级（user）作用域",
                    host.display_name()
                )));
            }
            let proj = project_dir
                .filter(|p| !p.as_os_str().is_empty())
                .ok_or_else(|| {
                    InspectError::InvalidOption(
                        "项目级（project）作用域必须指定有效的项目目录（projectDir）".to_string(),
                    )
                })?;
            if proj.to_string_lossy().contains('\0') {
                return Err(InspectError::InvalidOption(
                    "项目目录路径包含非法 NUL 字节".to_string(),
                ));
            }
            let canonical_project_dir = validate_existing_directory(proj, "项目目录")?;
            let rel_components: &[&str] = match host {
                McpHost::ClaudeCode => &[".mcp.json"],
                McpHost::Codex => &[".codex", "config.toml"],
                McpHost::Antigravity | McpHost::GenericJson => unreachable!(),
            };
            validate_project_scoped_target(&canonical_project_dir, rel_components)
        }
    }
}

/// 逐级校验 `canonical_project_dir` 下的子目录与目标文件：
/// 拒绝任何符号链接组件、非目录父组件与非普通文件目标，并确保规范化父目录严格位于项目目录内。
fn validate_project_scoped_target(
    canonical_project_dir: &Path,
    rel_components: &[&str],
) -> Result<PathBuf, InspectError> {
    let mut cur = canonical_project_dir.to_path_buf();
    let Some((file_part, parent_parts)) = rel_components.split_last() else {
        return Err(InspectError::InvalidOption(
            "内部错误：项目级配置相对路径为空".to_string(),
        ));
    };

    let mut existing_deepest_parent = canonical_project_dir.to_path_buf();
    let mut parent_missing = false;

    for part in parent_parts {
        cur.push(part);
        if parent_missing {
            continue;
        }
        match fs::symlink_metadata(&cur) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                parent_missing = true;
            }
            Err(source) => {
                return Err(InspectError::Io {
                    path: cur.display().to_string(),
                    source,
                });
            }
            Ok(meta) => {
                let ft = meta.file_type();
                if ft.is_symlink() {
                    return Err(InspectError::InvalidOption(format!(
                        "项目级配置路径包含符号链接组件，拒绝越界访问：{}",
                        cur.display()
                    )));
                }
                if !ft.is_dir() {
                    return Err(InspectError::InvalidOption(format!(
                        "项目级配置的父路径不是有效目录：{}",
                        cur.display()
                    )));
                }
                let canonical_parent =
                    fs::canonicalize(&cur).map_err(|source| InspectError::Io {
                        path: cur.display().to_string(),
                        source,
                    })?;
                if !canonical_parent.starts_with(canonical_project_dir) {
                    return Err(InspectError::InvalidOption(format!(
                        "项目级配置父目录越出所选项目目录范围：{}",
                        cur.display()
                    )));
                }
                existing_deepest_parent = canonical_parent;
            }
        }
    }

    if !existing_deepest_parent.starts_with(canonical_project_dir) {
        return Err(InspectError::InvalidOption(format!(
            "项目级配置父目录越出所选项目目录范围：{}",
            existing_deepest_parent.display()
        )));
    }

    let target = cur.join(file_part);
    if !parent_missing {
        match fs::symlink_metadata(&target) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(InspectError::Io {
                    path: target.display().to_string(),
                    source,
                });
            }
            Ok(meta) => {
                let ft = meta.file_type();
                if ft.is_symlink() {
                    return Err(InspectError::InvalidOption(format!(
                        "项目级配置文件为符号链接，拒绝越界访问或覆盖：{}",
                        target.display()
                    )));
                }
                if !ft.is_file() {
                    return Err(InspectError::InvalidOption(format!(
                        "项目级配置目标路径不是普通文件：{}",
                        target.display()
                    )));
                }
                let canonical_target =
                    fs::canonicalize(&target).map_err(|source| InspectError::Io {
                        path: target.display().to_string(),
                        source,
                    })?;
                if !canonical_target.starts_with(canonical_project_dir) {
                    return Err(InspectError::InvalidOption(format!(
                        "项目级配置文件越出所选项目目录范围：{}",
                        target.display()
                    )));
                }
            }
        }
    }

    Ok(target)
}

/// 构造最小权限 MCP 启动参数（绝不生成 `--unrestricted-paths`）。
pub fn build_mcp_args(allow_dirs: &[PathBuf], data_level: DataAccessLevel) -> Vec<String> {
    let mut args = Vec::with_capacity(1 + allow_dirs.len() * 2 + 2);
    args.push("mcp".to_string());
    for dir in allow_dirs {
        args.push("--allow-dir".to_string());
        args.push(dir.to_string_lossy().into_owned());
    }
    args.push("--data-level".to_string());
    args.push(data_level.as_str().to_string());
    args
}

pub(super) fn validate_command_path_text(ottok_bin: &Path) -> Result<String, InspectError> {
    let raw = ottok_bin.to_string_lossy().into_owned();
    if raw.is_empty() {
        return Err(InspectError::InvalidOption(
            "ottok 可执行文件路径不能为空".to_string(),
        ));
    }
    if raw.contains('\0') {
        return Err(InspectError::InvalidOption(
            "ottok 可执行文件路径包含非法 NUL 字节".to_string(),
        ));
    }
    Ok(raw)
}

pub(super) fn validate_existing_directory(
    dir: &Path,
    label: &str,
) -> Result<PathBuf, InspectError> {
    let sym_meta = fs::symlink_metadata(dir).map_err(|source| InspectError::Io {
        path: dir.display().to_string(),
        source,
    })?;
    let meta = if sym_meta.file_type().is_symlink() {
        fs::metadata(dir).map_err(|source| InspectError::Io {
            path: dir.display().to_string(),
            source,
        })?
    } else {
        sym_meta
    };
    if !meta.is_dir() {
        return Err(InspectError::InvalidOption(format!(
            "{label} {} 不是有效目录（拒绝普通文件或特殊文件）",
            dir.display()
        )));
    }
    fs::canonicalize(dir).map_err(|source| InspectError::Io {
        path: dir.display().to_string(),
        source,
    })
}

/// 校验并规范化授权目录列表：严禁调用 `.trim()`，精确保留原始路径（包含首尾空格目录名）。
pub(super) fn validate_and_canonicalize_allow_dirs(
    allow_dirs: &[String],
) -> Result<Vec<PathBuf>, InspectError> {
    if allow_dirs.is_empty() {
        return Err(InspectError::InvalidOption(
            "至少需要指定一个授权目录（--allow-dir），遵循最小权限原则禁止无限制路径访问"
                .to_string(),
        ));
    }
    let mut canonical = Vec::with_capacity(allow_dirs.len());
    let mut seen = HashSet::with_capacity(allow_dirs.len());
    for raw in allow_dirs {
        if raw.is_empty() {
            return Err(InspectError::InvalidOption(
                "授权目录列表包含空路径，请检查 --allow-dir 参数".to_string(),
            ));
        }
        if raw.contains('\0') {
            return Err(InspectError::InvalidOption(
                "授权目录路径包含非法 NUL 字节".to_string(),
            ));
        }
        let canon = validate_existing_directory(Path::new(raw), "授权目录")?;
        if seen.insert(canon.clone()) {
            canonical.push(canon);
        }
    }
    Ok(canonical)
}

pub(super) fn ensure_parent_dirs_not_blocking(target_path: &Path) -> Result<(), InspectError> {
    for ancestor in target_path.ancestors().skip(1) {
        if ancestor.as_os_str().is_empty() {
            break;
        }
        match fs::symlink_metadata(ancestor) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(InspectError::Io {
                    path: ancestor.display().to_string(),
                    source,
                });
            }
            Ok(meta) => {
                let is_dir = if meta.file_type().is_symlink() {
                    fs::metadata(ancestor).map(|m| m.is_dir()).unwrap_or(false)
                } else {
                    meta.is_dir()
                };
                if !is_dir {
                    return Err(InspectError::InvalidOption(format!(
                        "目标配置文件的父路径 {} 不是目录，无法写入",
                        ancestor.display()
                    )));
                }
                break;
            }
        }
    }
    Ok(())
}

pub(super) fn build_host_cli_command(
    host: McpHost,
    scope: McpConfigScope,
    server_name: &str,
    command: &str,
    args: &[String],
) -> Option<String> {
    let mut tail = Vec::with_capacity(1 + args.len());
    tail.push(shell_quote(command));
    for arg in args {
        tail.push(shell_quote(arg));
    }
    let tail_joined = tail.join(" ");
    match (host, scope) {
        (McpHost::ClaudeCode, McpConfigScope::User) => Some(format!(
            "claude mcp add --scope user {server_name} -- {tail_joined}"
        )),
        (McpHost::ClaudeCode, McpConfigScope::Project) => Some(format!(
            "claude mcp add --scope project {server_name} -- {tail_joined}"
        )),
        (McpHost::Codex, McpConfigScope::User) => {
            Some(format!("codex mcp add {server_name} -- {tail_joined}"))
        }
        _ => None,
    }
}

fn shell_quote(raw: &str) -> String {
    if !raw.is_empty()
        && raw.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b':' | b'=' | b'@')
        })
    {
        return raw.to_string();
    }
    let escaped = raw.replace('\'', "'\\''");
    format!("'{escaped}'")
}
