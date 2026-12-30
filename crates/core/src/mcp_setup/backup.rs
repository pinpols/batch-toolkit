//! 配置文件跨进程互斥锁、有界读取（自动剥离前导 UTF-8 BOM 并保留原始字节与权限）、
//! 提交前外部变更检测、排他时间戳 `.bak` 备份与严格权限原子落盘。

use std::fs::{self, File, TryLockError};
use std::io::{self, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::atomic::{
    AtomicOutputFile, ensure_target_is_replaceable_file, open_lock_file_with_mode,
    write_new_file_exclusive_with_mode,
};
use crate::inspect::InspectError;
use crate::path_guard::reject_special_input_path;

/// 宿主配置文件单次读取上限（32 MiB，防异常超大文件导致内存膨胀）。
const MAX_CONFIG_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// 配置文件、锁文件与 `.bak` 备份在 Unix 下的默认严格权限（仅当前用户可读写）。
pub(super) const STRICT_CONFIG_FILE_MODE: u32 = 0o600;
/// 跨进程配置锁最大等待时间（5 秒）。
const CONFIG_LOCK_TIMEOUT: Duration = Duration::from_secs(5);
/// 跨进程配置锁退避轮询间隔（15 毫秒）。
const CONFIG_LOCK_RETRY_SLEEP: Duration = Duration::from_millis(15);

pub(super) struct ExistingConfigFile {
    pub raw_bytes: Vec<u8>,
    pub text: String,
    pub unix_mode: Option<u32>,
}

/// 跨进程配置互斥锁守卫：锁定同目录 `<filename>.ottok.lock`（Unix `0o600`），
/// 使用 OS 文件锁（`File::try_lock`）保证进程崩溃后内核自动释放、无残留死锁风险。
pub(super) struct ConfigFileLock {
    file: File,
}

impl ConfigFileLock {
    pub(super) fn acquire(config_path: &Path) -> Result<Self, InspectError> {
        let file_name = config_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("mcp-config");
        let lock_name = format!("{file_name}.ottok.lock");
        let lock_path = match config_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                fs::create_dir_all(parent).map_err(|source| InspectError::Io {
                    path: parent.display().to_string(),
                    source,
                })?;
                parent.join(lock_name)
            }
            _ => PathBuf::from(lock_name),
        };

        let file = open_lock_file_with_mode(&lock_path, Some(STRICT_CONFIG_FILE_MODE)).map_err(
            |source| InspectError::Io {
                path: lock_path.display().to_string(),
                source,
            },
        )?;

        let deadline = Instant::now().checked_add(CONFIG_LOCK_TIMEOUT);
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { file }),
                Err(TryLockError::WouldBlock) => {
                    if deadline.is_some_and(|d| Instant::now() >= d) {
                        return Err(InspectError::InvalidOption(format!(
                            "等待配置文件锁超时（5s），可能存在其他 ottok 进程正在修改 {}",
                            config_path.display()
                        )));
                    }
                    thread::sleep(CONFIG_LOCK_RETRY_SLEEP);
                }
                Err(TryLockError::Error(source)) => {
                    return Err(InspectError::Io {
                        path: lock_path.display().to_string(),
                        source,
                    });
                }
            }
        }
    }
}

impl Drop for ConfigFileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// 提交前外部冲突检测：重新读取磁盘目标并核对存在性与原始字节，若已被外部进程修改则立即中止。
pub(super) fn verify_config_unchanged_before_commit(
    config_path: &Path,
    expected_raw_bytes: Option<&[u8]>,
) -> Result<(), InspectError> {
    ensure_target_is_replaceable_file(config_path)?;
    let current = read_existing_config_bounded(config_path)?;
    let unchanged = match (expected_raw_bytes, current.as_ref()) {
        (None, None) => true,
        (Some(expected), Some(cur)) => cur.raw_bytes.as_slice() == expected,
        _ => false,
    };
    if !unchanged {
        return Err(InspectError::InvalidOption(format!(
            "提交前检测到配置文件 {} 已被外部进程修改，为避免覆盖外部变更已中止写入，请重试",
            config_path.display()
        )));
    }
    Ok(())
}

/// 根据已有文件权限计算目标替换文件的安全权限：
/// - 新建文件统一 `0o600`；
/// - 替换已有文件时保留原有严格权限并屏蔽 group/other 位（`existing & 0o600`），绝不放宽权限。
pub(super) fn compute_target_unix_mode(existing: Option<&ExistingConfigFile>) -> Option<u32> {
    let mode = match existing.and_then(|e| e.unix_mode) {
        Some(existing_mode) => {
            let tightened = existing_mode & STRICT_CONFIG_FILE_MODE;
            if tightened == 0 {
                STRICT_CONFIG_FILE_MODE
            } else {
                tightened
            }
        }
        None => STRICT_CONFIG_FILE_MODE,
    };
    Some(mode)
}

/// 以有界流式方式读取已有配置文件（拒绝特殊文件/目录，限制最大 32 MiB）；
/// 自动剥离前导 UTF-8 BOM（`\u{FEFF}`）供 JSON/TOML 解析，同时完整保留 `raw_bytes` 与原有权限位。
pub(super) fn read_existing_config_bounded(
    path: &Path,
) -> Result<Option<ExistingConfigFile>, InspectError> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(InspectError::Io {
                path: path.display().to_string(),
                source,
            });
        }
        Ok(_) => {}
    }

    reject_special_input_path(path)?;

    let file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;

    #[cfg(unix)]
    let unix_mode = file.metadata().ok().map(|m| m.permissions().mode() & 0o777);
    #[cfg(not(unix))]
    let unix_mode: Option<u32> = None;

    let mut reader = BufReader::new(file).take(MAX_CONFIG_FILE_BYTES + 1);
    let mut raw_bytes = Vec::new();
    reader
        .read_to_end(&mut raw_bytes)
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
    if raw_bytes.len() as u64 > MAX_CONFIG_FILE_BYTES {
        return Err(InspectError::InvalidOption(format!(
            "配置文件 {} 超过安全读取上限（32 MiB），拒绝自动修改",
            path.display()
        )));
    }
    let decoded = std::str::from_utf8(&raw_bytes).map_err(|_| {
        InspectError::InvalidOption(format!(
            "配置文件 {} 不是合法的 UTF-8 编码文本，拒绝覆盖",
            path.display()
        ))
    })?;
    let text = decoded
        .strip_prefix('\u{FEFF}')
        .unwrap_or(decoded)
        .to_string();
    Ok(Some(ExistingConfigFile {
        raw_bytes,
        text,
        unix_mode,
    }))
}

/// 在同目录以排他方式（`create_new(true)` + Unix `0o600`）创建时间戳 `.bak` 备份文件；
/// 遇 `AlreadyExists` 自动追加递增序号 `-1`、`-2`... 重试，绝不覆盖已有备份。
pub(super) fn create_timestamped_backup(
    config_path: &Path,
    original_bytes: &[u8],
) -> Result<PathBuf, InspectError> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file_name = config_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("mcp-config");
    let parent = config_path.parent();

    for attempt in 0..10_000u64 {
        let bak_name = if attempt == 0 {
            format!("{file_name}.{ts}.bak")
        } else {
            format!("{file_name}.{ts}-{attempt}.bak")
        };
        let candidate = match parent {
            Some(p) if !p.as_os_str().is_empty() => p.join(bak_name),
            _ => PathBuf::from(bak_name),
        };

        match write_new_file_exclusive_with_mode(
            &candidate,
            original_bytes,
            Some(STRICT_CONFIG_FILE_MODE),
        ) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(InspectError::Io {
                    path: candidate.display().to_string(),
                    source,
                });
            }
        }
    }

    Err(InspectError::InvalidOption(format!(
        "无法为 {} 分配唯一的备份文件名",
        config_path.display()
    )))
}

pub(super) fn write_atomic_text_with_mode(
    path: &Path,
    content: &str,
    unix_mode: Option<u32>,
) -> Result<(), InspectError> {
    let mut atomic =
        AtomicOutputFile::create_with_mode(path, unix_mode).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
    atomic
        .writer_mut()
        .and_then(|w| w.write_all(content.as_bytes()))
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
    atomic.commit().map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })
}
