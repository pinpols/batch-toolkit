//! MCP 宿主配置与自检的公开 DTO 与枚举定义（严格 `camelCase` / `kebab-case`）。

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::tool_registry::DataAccessLevel;

/// 支持一键配置的本地 AI 宿主类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum McpHost {
    ClaudeCode,
    Codex,
    Antigravity,
    GenericJson,
}

impl McpHost {
    /// 全部受支持宿主清单（稳定展示顺序）。
    pub const ALL: [Self; 4] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::Antigravity,
        Self::GenericJson,
    ];

    /// 返回全部受支持宿主切片。
    pub fn all() -> &'static [Self] {
        &Self::ALL
    }

    /// 返回规范 kebab-case 标识。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::GenericJson => "generic-json",
        }
    }

    /// 返回面向用户的展示名称。
    pub fn display_name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::GenericJson => "通用 MCP (JSON)",
        }
    }

    /// 返回宿主配置文件格式。
    pub fn format(self) -> McpConfigFormat {
        match self {
            Self::Codex => McpConfigFormat::Toml,
            Self::ClaudeCode | Self::Antigravity | Self::GenericJson => McpConfigFormat::Json,
        }
    }

    /// 该宿主是否支持项目级配置作用域。
    pub fn supports_project_scope(self) -> bool {
        matches!(self, Self::ClaudeCode | Self::Codex)
    }

    /// 该宿主是否支持自动写入/卸载本地配置文件。
    pub fn supports_auto_apply(self) -> bool {
        !matches!(self, Self::GenericJson)
    }
}

impl fmt::Display for McpHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for McpHost {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude-code" => Ok(Self::ClaudeCode),
            "codex" => Ok(Self::Codex),
            "antigravity" => Ok(Self::Antigravity),
            "generic-json" => Ok(Self::GenericJson),
            other => Err(format!(
                "不支持的 MCP 宿主 '{other}'（支持：claude-code / codex / antigravity / generic-json）"
            )),
        }
    }
}

/// MCP 配置写入作用域。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum McpConfigScope {
    #[default]
    User,
    Project,
}

impl McpConfigScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
        }
    }
}

impl fmt::Display for McpConfigScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for McpConfigScope {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "user" => Ok(Self::User),
            "project" => Ok(Self::Project),
            other => Err(format!(
                "无效的配置作用域 '{other}'（仅支持 user / project）"
            )),
        }
    }
}

/// 宿主配置文件语法格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum McpConfigFormat {
    Json,
    Toml,
}

impl McpConfigFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Toml => "toml",
        }
    }
}

impl fmt::Display for McpConfigFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// MCP 配置预览与写入请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSetupRequest {
    pub host: McpHost,
    #[serde(default)]
    pub scope: McpConfigScope,
    #[serde(default)]
    pub project_dir: Option<String>,
    pub allow_dirs: Vec<String>,
    #[serde(default)]
    pub data_level: DataAccessLevel,
    #[serde(default)]
    pub server_name: Option<String>,
}

/// 单个宿主的当前配置检测状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpHostStatus {
    pub host: McpHost,
    pub display_name: String,
    pub format: McpConfigFormat,
    pub supports_project_scope: bool,
    pub supports_auto_apply: bool,
    pub config_path: String,
    pub config_exists: bool,
    pub configured: bool,
    pub configured_command: Option<String>,
    pub configured_args: Vec<String>,
    pub parse_error: Option<String>,
}

/// 配置写入前的只读预览结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSetupPreview {
    pub host: McpHost,
    pub scope: McpConfigScope,
    pub format: McpConfigFormat,
    pub supports_auto_apply: bool,
    pub config_path: String,
    pub command: String,
    pub args: Vec<String>,
    pub snippet: String,
    pub cli_command: Option<String>,
    pub already_configured: bool,
    pub warnings: Vec<String>,
}

/// 配置写入或卸载执行结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpApplyResult {
    pub host: McpHost,
    pub scope: McpConfigScope,
    pub config_path: String,
    pub backup_path: Option<String>,
    pub applied: bool,
    pub removed: bool,
    pub message: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Doctor 单项自检结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDoctorCheck {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

/// Doctor 综合自检报告。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDoctorReport {
    pub ok: bool,
    pub binary_path: String,
    pub protocol_version: Option<String>,
    pub tool_count: usize,
    pub expected_tool_count: usize,
    pub checks: Vec<McpDoctorCheck>,
    pub host_statuses: Vec<McpHostStatus>,
}

/// 单次配置文件解析检查结果（`inspect` / `preview` / `apply` / `uninstall` 共用单一真源）。
pub(super) struct ConfigInspection {
    pub configured: bool,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub parse_error: Option<String>,
}
