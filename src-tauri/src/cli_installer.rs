use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const PROFILE_START_MARKER: &str = "# >>> OttoK CLI >>>";
const PROFILE_END_MARKER: &str = "# <<< OttoK CLI <<<";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliInstallStatus {
    pub platform: String,
    pub target_dir: String,
    pub target_bin: String,
    pub installed: bool,
    pub in_path: bool,
    pub source_found: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliInstallResult {
    pub installed: bool,
    pub target_bin: String,
    pub path_updated: bool,
    pub message: String,
}

fn current_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn bin_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "ottok.exe"
    } else {
        "ottok"
    }
}

/// 解析默认 CLI 安装目录：Windows 有 D 盘优先 `D:\OttoK\cli`，否则 `C:\OttoK\cli`；macOS/Linux 使用 `~/.local/bin`。
pub fn resolve_target_dir() -> Result<PathBuf, String> {
    if cfg!(target_os = "windows") {
        let d_drive = Path::new("D:\\");
        if d_drive.exists() {
            Ok(PathBuf::from("D:\\OttoK\\cli"))
        } else {
            Ok(PathBuf::from("C:\\OttoK\\cli"))
        }
    } else {
        let home = env::var("HOME").map_err(|_| "无法获取用户 HOME 目录".to_string())?;
        Ok(PathBuf::from(home).join(".local").join("bin"))
    }
}

/// 定位随应用打包或本地构建的 `ottok` 可执行文件。
fn locate_source_binary() -> Option<PathBuf> {
    let name = bin_name();
    let mut candidates = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(name));
            // Windows / Linux 安装包内嵌资源目录：<install_dir>/resources/ottok(.exe)
            candidates.push(dir.join("resources").join(name));
            // macOS .app/Contents/MacOS/../Resources/(resources/)ottok
            candidates.push(dir.join("../Resources/resources").join(name));
            candidates.push(dir.join("../Resources").join(name));
            // 开发模式：src-tauri/target/debug/batch-toolkit → workspace target/debug/ottok
            candidates.push(dir.join("../../../target/release").join(name));
            candidates.push(dir.join("../../../target/debug").join(name));
        }
    }
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join("target/release").join(name));
        candidates.push(cwd.join("target/debug").join(name));
        candidates.push(cwd.join("../target/release").join(name));
        candidates.push(cwd.join("../target/debug").join(name));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// 解析 MCP 配置与自检优先使用的 `ottok` 二进制路径：
/// 1. 优先已安装的 `target_bin`（存在且为文件）；
/// 2. 其次应用内嵌或本地构建的 `locate_source_binary()`；
/// 3. 否则回退至预期安装路径 `target_bin`（供 Preview 展示预期路径，Doctor 会在未安装时明确告警）。
pub fn resolve_mcp_binary() -> PathBuf {
    let target_bin = resolve_target_dir().ok().map(|dir| dir.join(bin_name()));
    if let Some(ref installed) = target_bin {
        if installed.is_file() {
            return installed.clone();
        }
    }
    if let Some(source) = locate_source_binary() {
        return source;
    }
    target_bin.unwrap_or_else(|| PathBuf::from(bin_name()))
}

fn is_dir_in_env_path(target_dir: &Path) -> bool {
    let target_str = target_dir.to_string_lossy();
    if let Ok(path_var) = env::var("PATH") {
        for entry in env::split_paths(&path_var) {
            if entry == target_dir
                || entry
                    .to_string_lossy()
                    .eq_ignore_ascii_case(target_str.as_ref())
            {
                return true;
            }
        }
    }
    // 兼容刚写入 ~/.zshrc 或 ~/.bashrc 尚未重开终端的情况
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(home) = env::var("HOME") {
            for profile in unix_shell_profiles(&home) {
                if let Ok(content) = fs::read_to_string(profile) {
                    if content.contains(PROFILE_START_MARKER) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn get_cli_install_status() -> Result<CliInstallStatus, String> {
    let target_dir = resolve_target_dir()?;
    let target_bin = target_dir.join(bin_name());
    Ok(CliInstallStatus {
        platform: current_platform().to_string(),
        target_dir: target_dir.to_string_lossy().to_string(),
        target_bin: target_bin.to_string_lossy().to_string(),
        installed: target_bin.is_file(),
        in_path: is_dir_in_env_path(&target_dir),
        source_found: locate_source_binary().is_some(),
    })
}

pub fn install_cli_to_path() -> Result<CliInstallResult, String> {
    let source = locate_source_binary().ok_or_else(|| {
        "未在本机找到 ottok 可执行文件（请先从 Releases 下载 CLI 或执行 cargo build -p batch-toolkit-cli）"
            .to_string()
    })?;
    let target_dir = resolve_target_dir()?;
    fs::create_dir_all(&target_dir).map_err(|e| format!("创建安装目录失败: {e}"))?;

    let target_bin = target_dir.join(bin_name());
    fs::copy(&source, &target_bin).map_err(|e| format!("复制 ottok 可执行文件失败: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&target_bin, perms).map_err(|e| format!("设置执行权限失败: {e}"))?;
    }

    let path_updated = configure_user_path(&target_dir)?;

    Ok(CliInstallResult {
        installed: true,
        target_bin: target_bin.to_string_lossy().to_string(),
        path_updated,
        message: if path_updated {
            format!(
                "已安装 ottok 至 {} 并写入用户 PATH（新开终端即可直接运行 ottok）",
                target_bin.display()
            )
        } else {
            format!("已安装 ottok 至 {}，可直接运行 ottok", target_bin.display())
        },
    })
}

pub fn uninstall_cli_from_path() -> Result<CliInstallResult, String> {
    let target_dir = resolve_target_dir()?;
    let target_bin = target_dir.join(bin_name());
    if target_bin.is_file() {
        fs::remove_file(&target_bin).map_err(|e| format!("删除 ottok 文件失败: {e}"))?;
    }
    let path_updated = remove_user_path(&target_dir)?;
    Ok(CliInstallResult {
        installed: false,
        target_bin: target_bin.to_string_lossy().to_string(),
        path_updated,
        message: "已卸载 ottok 命令行并清理用户 PATH 配置".to_string(),
    })
}

#[cfg(not(target_os = "windows"))]
fn unix_shell_profiles(home: &str) -> Vec<PathBuf> {
    let base = PathBuf::from(home);
    vec![
        base.join(".zshrc"),
        base.join(".bashrc"),
        base.join(".bash_profile"),
        base.join(".profile"),
    ]
}

#[cfg(not(target_os = "windows"))]
fn strip_marker_block(existing: &str) -> Option<String> {
    let (start, end) = (
        existing.find(PROFILE_START_MARKER)?,
        existing.find(PROFILE_END_MARKER)?,
    );
    if end < start {
        return None;
    }
    let end_idx = end + PROFILE_END_MARKER.len();
    let mut cleaned = String::with_capacity(existing.len());
    cleaned.push_str(existing[..start].trim_end());
    cleaned.push('\n');
    cleaned.push_str(existing[end_idx..].trim_start_matches('\n'));
    Some(cleaned)
}

#[cfg(not(target_os = "windows"))]
fn configure_user_path(target_dir: &Path) -> Result<bool, String> {
    let home = env::var("HOME").map_err(|_| "无法获取用户 HOME 目录".to_string())?;
    let profiles = unix_shell_profiles(&home);
    let mut targets: Vec<PathBuf> = profiles.iter().filter(|p| p.is_file()).cloned().collect();
    if targets.is_empty() {
        let default_rc = if cfg!(target_os = "macos") {
            ".zshrc"
        } else {
            ".bashrc"
        };
        targets.push(PathBuf::from(&home).join(default_rc));
    }

    let block = format!(
        "\n{PROFILE_START_MARKER}\nexport PATH=\"{}:$PATH\"\n{PROFILE_END_MARKER}\n",
        target_dir.display()
    );
    let mut any_updated = false;
    for profile in targets {
        let existing = fs::read_to_string(&profile).unwrap_or_default();
        if existing.contains(PROFILE_START_MARKER) {
            continue;
        }
        let mut updated = existing;
        updated.push_str(&block);
        fs::write(&profile, updated)
            .map_err(|e| format!("更新 {} 失败: {e}", profile.display()))?;
        any_updated = true;
    }
    Ok(any_updated)
}

#[cfg(not(target_os = "windows"))]
fn remove_user_path(_target_dir: &Path) -> Result<bool, String> {
    let home = env::var("HOME").map_err(|_| "无法获取用户 HOME 目录".to_string())?;
    let mut any_updated = false;
    for profile in unix_shell_profiles(&home) {
        let Ok(existing) = fs::read_to_string(&profile) else {
            continue;
        };
        if let Some(cleaned) = strip_marker_block(&existing) {
            fs::write(&profile, cleaned)
                .map_err(|e| format!("清理 {} 失败: {e}", profile.display()))?;
            any_updated = true;
        }
    }
    Ok(any_updated)
}

#[cfg(target_os = "windows")]
fn configure_user_path(target_dir: &Path) -> Result<bool, String> {
    use std::process::Command;
    let dir_str = target_dir.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         if (-not $p) {{ $p = '' }}; \
         $parts = $p.Split(';') | Where-Object {{ $_ -ne '' }}; \
         if ($parts -notcontains '{dir_str}') {{ \
           $next = ($parts + '{dir_str}') -join ';'; \
           [Environment]::SetEnvironmentVariable('Path', $next, 'User'); \
           Write-Output 'UPDATED' \
         }}"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .map_err(|e| format!("调用 PowerShell 配置用户 PATH 失败: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).contains("UPDATED"))
}

#[cfg(target_os = "windows")]
fn remove_user_path(target_dir: &Path) -> Result<bool, String> {
    use std::process::Command;
    let dir_str = target_dir.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         if ($p) {{ \
           $parts = $p.Split(';') | Where-Object {{ $_ -ne '' -and $_ -ne '{dir_str}' }}; \
           [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User'); \
           Write-Output 'UPDATED' \
         }}"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .map_err(|e| format!("调用 PowerShell 清理用户 PATH 失败: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).contains("UPDATED"))
}
