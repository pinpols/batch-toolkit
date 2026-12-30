//! 单个宿主与全量 4 宿主的只读配置状态检测。

use std::path::Path;

use crate::inspect::InspectError;

use super::backup::read_existing_config_bounded;
use super::config_json::inspect_json_entry;
use super::config_toml::inspect_toml_entry;
use super::paths::{resolve_host_config_path, validate_server_name};
use super::types::{ConfigInspection, McpConfigFormat, McpConfigScope, McpHost, McpHostStatus};

/// `inspect` / `preview` / `apply` / `uninstall` 共用的单一配置校验入口。
pub(super) fn inspect_existing_config_text(
    format: McpConfigFormat,
    content: &str,
    server_name: &str,
) -> ConfigInspection {
    match format {
        McpConfigFormat::Json => inspect_json_entry(content, server_name),
        McpConfigFormat::Toml => inspect_toml_entry(content, server_name),
    }
}

/// 在 `apply` / `uninstall` 写入或创建 `.bak` 之前执行的统一 fail-closed 前置校验。
pub(super) fn ensure_existing_config_valid_for_mutation(
    format: McpConfigFormat,
    content: &str,
    server_name: &str,
) -> Result<(), InspectError> {
    let inspected = inspect_existing_config_text(format, content, server_name);
    if let Some(err) = inspected.parse_error {
        return Err(InspectError::InvalidOption(format!(
            "现有配置文件存在异常，为避免损坏已有配置已拒绝写入：{err}"
        )));
    }
    Ok(())
}

/// 检测单个宿主在指定作用域下的配置状态（只读，不修改磁盘）。
pub fn inspect_mcp_host_status(
    host: McpHost,
    scope: McpConfigScope,
    home_dir: &Path,
    project_dir: Option<&Path>,
    server_name: Option<&str>,
) -> McpHostStatus {
    let display_name = host.display_name().to_string();
    let format = host.format();
    let supports_project_scope = host.supports_project_scope();
    let supports_auto_apply = host.supports_auto_apply();

    let resolved_name = match validate_server_name(server_name) {
        Ok(name) => name,
        Err(err) => {
            return McpHostStatus {
                host,
                display_name,
                format,
                supports_project_scope,
                supports_auto_apply,
                config_path: String::new(),
                config_exists: false,
                configured: false,
                configured_command: None,
                configured_args: Vec::new(),
                parse_error: Some(err.to_string()),
            };
        }
    };

    if host == McpHost::GenericJson {
        let parse_error = if scope == McpConfigScope::Project {
            Some(format!(
                "{} 不支持项目级（project）MCP 配置，请改用用户级（user）作用域",
                host.display_name()
            ))
        } else {
            None
        };
        return McpHostStatus {
            host,
            display_name,
            format,
            supports_project_scope,
            supports_auto_apply,
            config_path: String::new(),
            config_exists: false,
            configured: false,
            configured_command: None,
            configured_args: Vec::new(),
            parse_error,
        };
    }

    let config_path = match resolve_host_config_path(host, scope, home_dir, project_dir) {
        Ok(path) => path,
        Err(err) => {
            return McpHostStatus {
                host,
                display_name,
                format,
                supports_project_scope,
                supports_auto_apply,
                config_path: String::new(),
                config_exists: false,
                configured: false,
                configured_command: None,
                configured_args: Vec::new(),
                parse_error: Some(err.to_string()),
            };
        }
    };

    let path_str = config_path.display().to_string();
    let content = match read_existing_config_bounded(&config_path) {
        Ok(Some(existing)) => existing.text,
        Ok(None) => {
            return McpHostStatus {
                host,
                display_name,
                format,
                supports_project_scope,
                supports_auto_apply,
                config_path: path_str,
                config_exists: false,
                configured: false,
                configured_command: None,
                configured_args: Vec::new(),
                parse_error: None,
            };
        }
        Err(err) => {
            return McpHostStatus {
                host,
                display_name,
                format,
                supports_project_scope,
                supports_auto_apply,
                config_path: path_str,
                config_exists: true,
                configured: false,
                configured_command: None,
                configured_args: Vec::new(),
                parse_error: Some(err.to_string()),
            };
        }
    };

    let inspected = inspect_existing_config_text(format, &content, &resolved_name);

    McpHostStatus {
        host,
        display_name,
        format,
        supports_project_scope,
        supports_auto_apply,
        config_path: path_str,
        config_exists: true,
        configured: inspected.configured,
        configured_command: inspected.command,
        configured_args: inspected.args,
        parse_error: inspected.parse_error,
    }
}

/// 检测全部 4 个宿主（Claude Code / Codex / Antigravity / 通用 MCP JSON）的配置状态：
/// 当 `project_dir` 为 `Some` 时对支持项目级作用域的宿主检查项目配置，其余宿主检查用户级配置；
/// 当 `project_dir` 为 `None` 时统一检查用户级配置。
pub fn inspect_mcp_host_statuses(
    home_dir: &Path,
    project_dir: Option<&Path>,
    server_name: Option<&str>,
) -> Vec<McpHostStatus> {
    let effective_project = project_dir.filter(|p| !p.as_os_str().is_empty());
    McpHost::ALL
        .iter()
        .map(|&host| {
            let scope = if effective_project.is_some() && host.supports_project_scope() {
                McpConfigScope::Project
            } else {
                McpConfigScope::User
            };
            inspect_mcp_host_status(host, scope, home_dir, effective_project, server_name)
        })
        .collect()
}
