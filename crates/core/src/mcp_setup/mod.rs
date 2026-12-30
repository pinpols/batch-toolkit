//! 纯本地 MCP 宿主一键配置、安全合并、卸载与真实 stdio 握手自检引擎。
//! 供 `ottok mcp setup/uninstall/status/doctor` 与 Tauri 桌面端共同复用；
//! 严格零网络依赖、零新增第三方 crate、零 `unsafe`、零生产 `unwrap`/`expect`。

mod backup;
mod config_json;
mod config_toml;
mod doctor;
mod paths;
mod status;
mod types;

#[cfg(test)]
mod tests;

use std::path::Path;

use crate::atomic::ensure_target_is_replaceable_file;
use crate::inspect::InspectError;
use crate::tool_registry::DataAccessLevel;

pub use doctor::run_mcp_doctor;
pub use paths::{
    build_mcp_args, resolve_host_config_path, resolve_user_home_dir, validate_server_name,
};
pub use status::{inspect_mcp_host_status, inspect_mcp_host_statuses};
pub use types::{
    McpApplyResult, McpConfigFormat, McpConfigScope, McpDoctorCheck, McpDoctorReport, McpHost,
    McpHostStatus, McpSetupPreview, McpSetupRequest,
};

use backup::{
    ConfigFileLock, compute_target_unix_mode, create_timestamped_backup,
    read_existing_config_bounded, verify_config_unchanged_before_commit,
    write_atomic_text_with_mode,
};
use config_json::{merge_json_config, remove_json_config, render_json_snippet};
use config_toml::{merge_toml_config, remove_toml_config, render_toml_section};
use paths::{
    build_host_cli_command, ensure_parent_dirs_not_blocking, validate_and_canonicalize_allow_dirs,
    validate_command_path_text,
};
use status::ensure_existing_config_valid_for_mutation;

/// 默认 MCP 服务名称。
pub const DEFAULT_MCP_SERVER_NAME: &str = "ottok";
/// Doctor 握手自检默认超时（毫秒）。
pub const DEFAULT_DOCTOR_TIMEOUT_MS: u64 = 5_000;

/// 构造与数据访问等级绑定的共享安全警告列表（`preview_mcp_setup` 与 `apply_mcp_setup` 共用）。
fn build_setup_warnings(data_level: DataAccessLevel) -> Vec<String> {
    let mut warnings = Vec::new();
    if data_level == DataAccessLevel::Raw {
        warnings.push(
            "当前选择了原文模式（RAW）：虽仍会强制脱敏 Bearer/JWT/API Key/密码等凭据，但普通业务明文将返回给 AI 宿主，请仅在受控本地环境使用。"
                .to_string(),
        );
    }
    warnings
}

/// 生成 MCP 配置预览（纯只读，不落盘，执行严格最小权限、目录存在性与项目边界校验）。
pub fn preview_mcp_setup(
    request: &McpSetupRequest,
    ottok_bin: &Path,
    home_dir: &Path,
) -> Result<McpSetupPreview, InspectError> {
    let command = validate_command_path_text(ottok_bin)?;
    let server_name = validate_server_name(request.server_name.as_deref())?;
    let canonical_dirs = validate_and_canonicalize_allow_dirs(&request.allow_dirs)?;
    let project_path = request.project_dir.as_deref().map(Path::new);

    let args = build_mcp_args(&canonical_dirs, request.data_level);
    let format = request.host.format();
    let supports_auto_apply = request.host.supports_auto_apply();

    let (config_path_str, already_configured, existing_parse_error) =
        if request.host == McpHost::GenericJson {
            if request.scope == McpConfigScope::Project {
                return Err(InspectError::InvalidOption(format!(
                    "{} 不支持项目级（project）MCP 配置，请改用用户级（user）作用域",
                    request.host.display_name()
                )));
            }
            (String::new(), false, None)
        } else {
            let config_path =
                resolve_host_config_path(request.host, request.scope, home_dir, project_path)?;
            let status = inspect_mcp_host_status(
                request.host,
                request.scope,
                home_dir,
                project_path,
                Some(&server_name),
            );
            (
                config_path.display().to_string(),
                status.configured,
                status.parse_error,
            )
        };

    let snippet = match format {
        McpConfigFormat::Json => render_json_snippet(&server_name, &command, &args)?,
        McpConfigFormat::Toml => render_toml_section(&server_name, &command, &args),
    };
    let cli_command =
        build_host_cli_command(request.host, request.scope, &server_name, &command, &args);

    let mut warnings = build_setup_warnings(request.data_level);
    if ottok_bin.is_absolute() && !ottok_bin.is_file() {
        warnings.push(format!(
            "当前指定的 ottok 可执行文件尚不存在（{}），请先安装 CLI 或确认路径。",
            ottok_bin.display()
        ));
    }
    if let Some(parse_err) = existing_parse_error {
        warnings.push(format!(
            "现有配置文件存在解析问题（写入将被安全拒绝）：{parse_err}"
        ));
    }

    Ok(McpSetupPreview {
        host: request.host,
        scope: request.scope,
        format,
        supports_auto_apply,
        config_path: config_path_str,
        command,
        args,
        snippet,
        cli_command,
        already_configured,
        warnings,
    })
}

/// 将 MCP 配置安全合并并原子写入目标宿主配置文件（已有文件先创建 `0600` `.bak` 备份，目标文件保持/收紧为 `0600`）。
pub fn apply_mcp_setup(
    request: &McpSetupRequest,
    ottok_bin: &Path,
    home_dir: &Path,
) -> Result<McpApplyResult, InspectError> {
    if !request.host.supports_auto_apply() {
        return Err(InspectError::InvalidOption(format!(
            "{} 不支持自动写入配置文件，请复制生成的标准 JSON 片段并粘贴到目标 MCP 客户端（如 Cherry Studio / Cline / Claude Desktop）",
            request.host.display_name()
        )));
    }
    let command = validate_command_path_text(ottok_bin)?;
    let server_name = validate_server_name(request.server_name.as_deref())?;
    let canonical_dirs = validate_and_canonicalize_allow_dirs(&request.allow_dirs)?;

    let project_path = request.project_dir.as_deref().map(Path::new);
    let config_path =
        resolve_host_config_path(request.host, request.scope, home_dir, project_path)?;
    ensure_target_is_replaceable_file(&config_path)?;
    ensure_parent_dirs_not_blocking(&config_path)?;

    let _lock = ConfigFileLock::acquire(&config_path)?;
    let existing = read_existing_config_bounded(&config_path)?;
    if let Some(ref original) = existing {
        ensure_existing_config_valid_for_mutation(
            request.host.format(),
            &original.text,
            &server_name,
        )?;
    }
    let args = build_mcp_args(&canonical_dirs, request.data_level);

    let existing_text = existing.as_ref().map(|e| e.text.as_str());
    let merged = match request.host.format() {
        McpConfigFormat::Json => merge_json_config(existing_text, &server_name, &command, &args)?,
        McpConfigFormat::Toml => merge_toml_config(existing_text, &server_name, &command, &args)?,
    };

    let target_mode = compute_target_unix_mode(existing.as_ref());
    let expected_raw = existing.as_ref().map(|e| e.raw_bytes.as_slice());
    verify_config_unchanged_before_commit(&config_path, expected_raw)?;

    let backup_path = if let Some(ref original) = existing {
        Some(create_timestamped_backup(
            &config_path,
            &original.raw_bytes,
        )?)
    } else {
        None
    };

    verify_config_unchanged_before_commit(&config_path, expected_raw)?;
    write_atomic_text_with_mode(&config_path, &merged, target_mode)?;

    let backup_str = backup_path.as_ref().map(|p| p.display().to_string());
    let message = match &backup_str {
        Some(bak) => format!(
            "已将 {}（{}）MCP 配置写入 {}，原配置已备份至 {}",
            request.host.display_name(),
            server_name,
            config_path.display(),
            bak
        ),
        None => format!(
            "已将 {}（{}）MCP 配置写入 {}",
            request.host.display_name(),
            server_name,
            config_path.display()
        ),
    };

    Ok(McpApplyResult {
        host: request.host,
        scope: request.scope,
        config_path: config_path.display().to_string(),
        backup_path: backup_str,
        applied: true,
        removed: false,
        message,
        warnings: build_setup_warnings(request.data_level),
    })
}

/// 仅移除指定 `server_name` 的 MCP 配置条目，保留兄弟配置与注释；未配置时幂等返回 `removed: false`。
pub fn uninstall_mcp_setup(
    host: McpHost,
    scope: McpConfigScope,
    project_dir: Option<&Path>,
    server_name: Option<&str>,
    home_dir: &Path,
) -> Result<McpApplyResult, InspectError> {
    if !host.supports_auto_apply() {
        return Err(InspectError::InvalidOption(format!(
            "{} 无固定配置文件路径，不支持自动卸载，请在目标 MCP 客户端内直接删除对应服务条目",
            host.display_name()
        )));
    }
    let resolved_name = validate_server_name(server_name)?;
    let config_path = resolve_host_config_path(host, scope, home_dir, project_dir)?;
    ensure_target_is_replaceable_file(&config_path)?;

    // 若配置文件所在父目录尚未创建，目标文件必然不存在；直接幂等返回而不创建空父目录或锁文件
    if config_path
        .parent()
        .is_some_and(|p| !p.as_os_str().is_empty() && !p.exists())
    {
        return Ok(McpApplyResult {
            host,
            scope,
            config_path: config_path.display().to_string(),
            backup_path: None,
            applied: false,
            removed: false,
            message: format!(
                "{} 配置文件尚未创建（{}），无需移除",
                host.display_name(),
                config_path.display()
            ),
            warnings: Vec::new(),
        });
    }

    let _lock = ConfigFileLock::acquire(&config_path)?;
    let Some(existing) = read_existing_config_bounded(&config_path)? else {
        return Ok(McpApplyResult {
            host,
            scope,
            config_path: config_path.display().to_string(),
            backup_path: None,
            applied: false,
            removed: false,
            message: format!(
                "{} 配置文件尚未创建（{}），无需移除",
                host.display_name(),
                config_path.display()
            ),
            warnings: Vec::new(),
        });
    };

    ensure_existing_config_valid_for_mutation(host.format(), &existing.text, &resolved_name)?;

    let (removed, updated) = match host.format() {
        McpConfigFormat::Json => remove_json_config(&existing.text, &resolved_name)?,
        McpConfigFormat::Toml => remove_toml_config(&existing.text, &resolved_name)?,
    };

    if !removed {
        return Ok(McpApplyResult {
            host,
            scope,
            config_path: config_path.display().to_string(),
            backup_path: None,
            applied: false,
            removed: false,
            message: format!(
                "{} 配置中未找到 '{}' 条目，未做任何修改",
                host.display_name(),
                resolved_name
            ),
            warnings: Vec::new(),
        });
    }

    let target_mode = compute_target_unix_mode(Some(&existing));
    let expected_raw = Some(existing.raw_bytes.as_slice());
    verify_config_unchanged_before_commit(&config_path, expected_raw)?;

    let backup_path = create_timestamped_backup(&config_path, &existing.raw_bytes)?;
    verify_config_unchanged_before_commit(&config_path, expected_raw)?;
    write_atomic_text_with_mode(&config_path, &updated, target_mode)?;

    let backup_str = backup_path.display().to_string();
    Ok(McpApplyResult {
        host,
        scope,
        config_path: config_path.display().to_string(),
        backup_path: Some(backup_str.clone()),
        applied: false,
        removed: true,
        message: format!(
            "已从 {} 移除 '{}' MCP 配置，原配置已备份至 {}",
            config_path.display(),
            resolved_name,
            backup_str
        ),
        warnings: Vec::new(),
    })
}
