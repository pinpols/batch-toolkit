//! Core 层统一输入/输出路径安全守卫：
//! 防止相对路径、符号链接、硬链接或多输出参数指向同一文件导致静默清空或损坏原文件，
//! 并在打开任何文件句柄之前拦截目录、FIFO 命名管道、设备文件等特殊文件，避免阻塞与 FD 耗尽。
//! Unix 使用零句柄的 `(dev, ino)` 元数据识别，Windows 使用 `same-file` 物理句柄识别（零 `unsafe`）。

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[cfg(not(unix))]
use same_file::Handle;

use crate::inspect::InspectError;

#[derive(Debug, PartialEq, Eq)]
enum PathIdentity {
    /// Unix 物理文件标识 `(dev, ino)`：直接读取 `stat` 元数据，不打开 FD，不会在 FIFO 上阻塞。
    #[cfg(unix)]
    UnixInode(u64, u64),
    /// Windows 物理文件标识（卷序列号 + 文件索引）。
    #[cfg(not(unix))]
    WindowsHandle(Handle),
    /// 目标尚不存在时的逻辑规范化路径（已解析父目录符号链接）。
    Normalized(String),
}

/// 在打开任何输入文件句柄前预检路径类型，拒绝目录、FIFO 命名管道、设备文件、套接字等特殊文件。
/// 仅使用 `symlink_metadata` (`lstat`) 与 `metadata` (`stat`)，绝不在 FIFO 上阻塞。
pub fn reject_special_input_path(path: &Path) -> Result<(), InspectError> {
    let sym_meta = fs::symlink_metadata(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let ft = sym_meta.file_type();
    if ft.is_dir() {
        return Err(InspectError::InvalidOption(format!(
            "输入路径 {} 是目录而非普通文件",
            path.display()
        )));
    }
    if ft.is_symlink() {
        let target_meta = fs::metadata(path).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if target_meta.is_dir() {
            return Err(InspectError::InvalidOption(format!(
                "输入路径 {} 指向目录而非普通文件",
                path.display()
            )));
        }
        if !target_meta.is_file() {
            return Err(InspectError::InvalidOption(format!(
                "输入路径 {} 指向特殊文件（如命名管道/设备/套接字），拒绝打开",
                path.display()
            )));
        }
        return Ok(());
    }
    if !ft.is_file() {
        return Err(InspectError::InvalidOption(format!(
            "输入路径 {} 是特殊文件（如命名管道/设备/套接字），拒绝打开",
            path.display()
        )));
    }
    Ok(())
}

/// 路径访问围栏（Path Jail）：基于规范化路径组件级 `Path::starts_with` 校验，
/// 彻底拦截 `..` 穿越、字符串前缀绕过（如 `/data/in` vs `/data/in_secret`）、符号链接逃逸及特殊文件。
#[derive(Debug, Clone)]
pub struct PathJail {
    allowed_dirs: Vec<PathBuf>,
    unrestricted: bool,
}

impl PathJail {
    /// 创建路径围栏；当 `unrestricted == false` 时必须至少提供一个有效授权目录。
    pub fn new(allowed_dirs: Vec<PathBuf>, unrestricted: bool) -> Result<Self, InspectError> {
        if !unrestricted && allowed_dirs.is_empty() {
            return Err(InspectError::InvalidOption(
                "至少需要提供一个授权目录（--allow-dir）或显式开启非受限模式".to_string(),
            ));
        }

        let mut canonical_dirs = Vec::with_capacity(allowed_dirs.len());
        for dir in allowed_dirs {
            let meta = fs::metadata(&dir).map_err(|source| InspectError::Io {
                path: dir.display().to_string(),
                source,
            })?;
            if !meta.is_dir() {
                return Err(InspectError::InvalidOption(format!(
                    "授权路径 {} 不是有效目录",
                    dir.display()
                )));
            }
            let canonical = fs::canonicalize(&dir).map_err(|source| InspectError::Io {
                path: dir.display().to_string(),
                source,
            })?;
            canonical_dirs.push(canonical);
        }

        Ok(Self {
            allowed_dirs: canonical_dirs,
            unrestricted,
        })
    }

    /// 是否处于非受限模式。
    pub fn is_unrestricted(&self) -> bool {
        self.unrestricted
    }

    /// 返回规范化后的授权目录列表。
    pub fn allowed_dirs(&self) -> &[PathBuf] {
        &self.allowed_dirs
    }

    /// 检查规范化路径是否落在任意授权目录的组件子树内（禁止裸字符串前缀匹配）。
    pub fn contains_canonical(&self, canonical_path: &Path) -> bool {
        if self.unrestricted {
            return true;
        }
        self.allowed_dirs
            .iter()
            .any(|allowed| canonical_path.starts_with(allowed))
    }

    /// 校验输入文件路径：
    /// 1. 在受限模式下先通过最深已存在祖先解析逻辑规范路径并检查围栏归属，
    ///    杜绝对围栏外路径暴露文件是否存在或特殊文件类型的 oracle；
    /// 2. 确认落在围栏内（或非受限模式）后再执行特殊文件拦截与最终规范路径二次核验。
    pub fn validate_file(&self, path: &Path) -> Result<PathBuf, InspectError> {
        if !self.unrestricted {
            let candidate = resolve_candidate_for_jail(path);
            if !self.contains_canonical(&candidate) {
                return Err(InspectError::InvalidOption(
                    "路径越权：目标路径不在授权目录范围内".to_string(),
                ));
            }
        }
        reject_special_input_path(path)?;
        let canonical = fs::canonicalize(path).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if !self.contains_canonical(&canonical) {
            return Err(InspectError::InvalidOption(
                "路径越权：目标路径不在授权目录范围内".to_string(),
            ));
        }
        reject_special_input_path(&canonical)?;
        Ok(canonical)
    }

    /// 校验输入目录路径：受限模式下先校验围栏归属消除存在性 oracle，再确认是真实目录。
    pub fn validate_dir(&self, path: &Path) -> Result<PathBuf, InspectError> {
        if !self.unrestricted {
            let candidate = resolve_candidate_for_jail(path);
            if !self.contains_canonical(&candidate) {
                return Err(InspectError::InvalidOption(
                    "路径越权：目标路径不在授权目录范围内".to_string(),
                ));
            }
        }
        let sym_meta = fs::symlink_metadata(path).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let target_meta = if sym_meta.file_type().is_symlink() {
            fs::metadata(path).map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?
        } else {
            sym_meta
        };
        if !target_meta.is_dir() {
            return Err(InspectError::InvalidOption(format!(
                "输入路径 {} 不是有效目录",
                path.display()
            )));
        }
        let canonical = fs::canonicalize(path).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if !self.contains_canonical(&canonical) {
            return Err(InspectError::InvalidOption(
                "路径越权：目标路径不在授权目录范围内".to_string(),
            ));
        }
        Ok(canonical)
    }
}

/// 在不打开目标文件句柄（对 FIFO/设备零阻塞）的前提下，通过最深已存在祖先解析逻辑规范路径，
/// 用于在任何文件存在性或类型检查之前先判定是否越出 `PathJail` 边界。
fn resolve_candidate_for_jail(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let lexical = lexical_normalize_path(&abs);

    // 若叶节点存在且本身是符号链接，优先通过 canonicalize 或 read_link 解析其真实落点
    if let Ok(sym_meta) = fs::symlink_metadata(&lexical) {
        if sym_meta.file_type().is_symlink() {
            if let Ok(canon) = fs::canonicalize(&lexical) {
                return canon;
            }
            if let Ok(target) = fs::read_link(&lexical) {
                let joined = if target.is_absolute() {
                    target
                } else {
                    lexical.parent().map(|p| p.join(&target)).unwrap_or(target)
                };
                return canonicalize_deepest_ancestor(&lexical_normalize_path(&joined));
            }
        } else if !sym_meta.file_type().is_file() && !sym_meta.file_type().is_dir() {
            // 特殊文件（FIFO/设备/套接字）：只规范化父目录并拼回文件名，绝不触碰目标句柄
            if let (Some(parent), Some(name)) = (lexical.parent(), lexical.file_name()) {
                return canonicalize_deepest_ancestor(parent).join(name);
            }
            return lexical;
        }
    }

    canonicalize_deepest_ancestor(&lexical)
}

/// 沿父目录向上寻找最深已存在祖先并规范化，再拼回剩余相对组件。
fn canonicalize_deepest_ancestor(path: &Path) -> PathBuf {
    let mut cur = path.to_path_buf();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();

    loop {
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_dir()
                || meta.file_type().is_file()
                || meta.file_type().is_symlink()
            {
                if let Ok(mut canon) = fs::canonicalize(&cur) {
                    for seg in tail.into_iter().rev() {
                        canon.push(seg);
                    }
                    return lexical_normalize_path(&canon);
                }
            }
        }
        let Some(name) = cur.file_name().map(ToOwned::to_owned) else {
            break;
        };
        tail.push(name);
        if !cur.pop() {
            break;
        }
    }

    path.to_path_buf()
}

/// 纯词法折叠 `.` 与 `..` 组件（不访问文件系统）。
fn lexical_normalize_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 在解析物理身份前预检输出路径类型，拒绝目录、FIFO、设备文件、套接字等特殊文件。
fn reject_special_output_path(path: &Path) -> Result<(), InspectError> {
    let Ok(sym_meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    let ft = sym_meta.file_type();
    if ft.is_dir() {
        return Err(InspectError::InvalidOption(format!(
            "输出路径 {} 是已有目录，拒绝覆盖",
            path.display()
        )));
    }
    if ft.is_symlink() {
        // 若符号链接目标为目录或特殊文件，也立即拒绝
        if let Ok(target_meta) = fs::metadata(path) {
            if !target_meta.is_file() {
                return Err(InspectError::InvalidOption(format!(
                    "输出路径 {} 指向目录或特殊文件，拒绝覆盖",
                    path.display()
                )));
            }
        }
        return Ok(());
    }
    if !ft.is_file() {
        return Err(InspectError::InvalidOption(format!(
            "输出路径 {} 是特殊文件（如命名管道/设备/套接字），拒绝覆盖",
            path.display()
        )));
    }
    Ok(())
}

fn resolve_identity(path: &Path) -> PathIdentity {
    if let Ok(meta) = fs::metadata(path) {
        if meta.is_file() {
            #[cfg(unix)]
            {
                return PathIdentity::UnixInode(meta.dev(), meta.ino());
            }
            #[cfg(not(unix))]
            {
                if let Ok(handle) = Handle::from_path(path) {
                    return PathIdentity::WindowsHandle(handle);
                }
            }
        }
    }

    let resolved = resolve_logical_path(path);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        PathIdentity::Normalized(resolved.to_string_lossy().to_lowercase())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        PathIdentity::Normalized(resolved.to_string_lossy().into_owned())
    }
}

/// 当目标文件尚不存在时，规范化其父目录再拼接文件名，解决 `../a.csv` 与 `./a.csv` 或目录符号链接。
fn resolve_logical_path(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    if let (Some(parent), Some(name)) = (abs.parent(), abs.file_name()) {
        if let Ok(canon_parent) = fs::canonicalize(parent) {
            return canon_parent.join(name);
        }
    }
    abs
}

/// 校验所有输入路径与输出路径互不冲突，且多个输出路径之间也不冲突；同时拒绝特殊文件与目录输出。
pub fn ensure_distinct_io_paths(inputs: &[&Path], outputs: &[&Path]) -> Result<(), InspectError> {
    // 先校验所有输出路径不是目录或 FIFO/设备等特殊文件，避免后续打开句柄阻塞
    for &out in outputs {
        reject_special_output_path(out)?;
    }

    let input_ids: Vec<(PathIdentity, &Path)> =
        inputs.iter().map(|p| (resolve_identity(p), *p)).collect();
    let mut output_ids: Vec<(PathIdentity, &Path)> = Vec::with_capacity(outputs.len());

    for &out in outputs {
        let out_id = resolve_identity(out);
        for (in_id, in_path) in &input_ids {
            if &out_id == in_id {
                return Err(InspectError::InvalidOption(format!(
                    "为防止破坏原文件，输出路径 {} 不能与输入路径 {} 指向同一文件",
                    out.display(),
                    in_path.display()
                )));
            }
        }
        for (prev_id, prev_out) in &output_ids {
            if &out_id == prev_id {
                return Err(InspectError::InvalidOption(format!(
                    "多个输出路径冲突：{} 与 {} 指向同一文件",
                    out.display(),
                    prev_out.display()
                )));
            }
        }
        output_ids.push((out_id, out));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rejects_same_file_via_relative_and_hardlink_and_multi_output() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("src.csv");
        let other = dir.path().join("out.csv");
        fs::write(&src, "a,b\n1,2\n").unwrap();

        // 同路径拦截
        assert!(ensure_distinct_io_paths(&[&src], &[&src]).is_err());
        // 多输出同路径拦截
        assert!(ensure_distinct_io_paths(&[&src], &[&other, &other]).is_err());
        // 合法不同路径放行
        assert!(ensure_distinct_io_paths(&[&src], &[&other]).is_ok());

        // 跨平台硬链接拦截（Unix 与 Windows 均通过物理文件句柄识别同一实体）
        let hard = dir.path().join("src_hard.csv");
        if fs::hard_link(&src, &hard).is_ok() {
            assert!(
                ensure_distinct_io_paths(&[&src], &[&hard]).is_err(),
                "硬链接应被识别为同一物理文件"
            );
        }

        // Unix 符号链接拦截
        #[cfg(unix)]
        {
            let sym = dir.path().join("src_sym.csv");
            if std::os::unix::fs::symlink(&src, &sym).is_ok() {
                assert!(ensure_distinct_io_paths(&[&src], &[&sym]).is_err());
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_fifo_special_file_immediately_without_blocking() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("src.csv");
        let fifo = dir.path().join("out.fifo");
        fs::write(&src, "a,b\n1,2\n").unwrap();

        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo should be available on unix");
        assert!(status.success());

        let err = ensure_distinct_io_paths(&[&src], &[&fifo])
            .expect_err("FIFO 输出路径必须被立即拒绝而非阻塞打开");
        assert!(
            err.to_string().contains("特殊文件"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn path_jail_enforces_component_boundary_and_blocks_prefix_trick_and_traversal() {
        let root = tempdir().unwrap();
        let allow_dir = root.path().join("in");
        let secret_dir = root.path().join("in_secret");
        fs::create_dir_all(&allow_dir).unwrap();
        fs::create_dir_all(&secret_dir).unwrap();

        let ok_file = allow_dir.join("ok.csv");
        let secret_file = secret_dir.join("secret.csv");
        fs::write(&ok_file, "a\n1\n").unwrap();
        fs::write(&secret_file, "secret\n").unwrap();

        // 未提供授权目录且未开启 unrestricted 时必须 fail-closed
        assert!(PathJail::new(vec![], false).is_err());

        let jail = PathJail::new(vec![allow_dir.clone()], false).unwrap();
        assert!(!jail.is_unrestricted());
        assert_eq!(jail.allowed_dirs().len(), 1);

        // 合法文件与目录放行
        assert!(jail.validate_file(&ok_file).is_ok());
        assert!(jail.validate_dir(&allow_dir).is_ok());

        // 目录传给 validate_file 必须拒绝
        assert!(jail.validate_file(&allow_dir).is_err());
        // 普通文件传给 validate_dir 必须拒绝
        assert!(jail.validate_dir(&ok_file).is_err());

        // 字符串前缀伪装 `/in` vs `/in_secret` 必须拒绝
        assert!(jail.validate_file(&secret_file).is_err());
        assert!(jail.validate_dir(&secret_dir).is_err());

        // `..` 路径穿越必须拒绝
        let traversal = allow_dir.join("..").join("in_secret").join("secret.csv");
        assert!(jail.validate_file(&traversal).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn path_jail_blocks_symlink_escape_and_rejects_fifo_non_blockingly() {
        let root = tempdir().unwrap();
        let allow_dir = root.path().join("allow");
        let outside_dir = root.path().join("outside");
        fs::create_dir_all(&allow_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();

        let outside_file = outside_dir.join("leak.csv");
        fs::write(&outside_file, "secret\n").unwrap();

        let escape_link = allow_dir.join("escape.csv");
        std::os::unix::fs::symlink(&outside_file, &escape_link).unwrap();

        let escape_dir_link = allow_dir.join("escape_dir");
        std::os::unix::fs::symlink(&outside_dir, &escape_dir_link).unwrap();

        let jail = PathJail::new(vec![allow_dir.clone()], false).unwrap();
        assert!(
            jail.validate_file(&escape_link).is_err(),
            "指向授权目录外的符号链接文件必须被拦截"
        );
        assert!(
            jail.validate_dir(&escape_dir_link).is_err(),
            "指向授权目录外的符号链接目录必须被拦截"
        );

        // 即使在 unrestricted 模式下，FIFO 命名管道也必须在打开前立即拒绝且不阻塞
        let fifo = allow_dir.join("pipe.fifo");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo should be available on unix");
        assert!(status.success());

        assert!(reject_special_input_path(&fifo).is_err());
        assert!(jail.validate_file(&fifo).is_err());

        let unrestricted_jail = PathJail::new(vec![], true).unwrap();
        assert!(unrestricted_jail.validate_file(&fifo).is_err());
        assert!(unrestricted_jail.validate_file(&outside_file).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn path_jail_eliminates_existence_and_file_type_oracle_outside_allowed_dirs() {
        let root = tempdir().unwrap();
        let allow_dir = root.path().join("allow");
        let outside_dir = root.path().join("outside");
        fs::create_dir_all(&allow_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();

        let outside_file = outside_dir.join("exists.csv");
        fs::write(&outside_file, "a\n").unwrap();
        let outside_missing = outside_dir.join("definitely_nonexistent_98765.csv");
        let outside_fifo = outside_dir.join("outside.fifo");
        let status = std::process::Command::new("mkfifo")
            .arg(&outside_fifo)
            .status()
            .expect("mkfifo should be available on unix");
        assert!(status.success());

        let jail = PathJail::new(vec![allow_dir], false).unwrap();

        let e_file = jail.validate_file(&outside_file).unwrap_err().to_string();
        let e_missing = jail
            .validate_file(&outside_missing)
            .unwrap_err()
            .to_string();
        let e_dir = jail.validate_file(&outside_dir).unwrap_err().to_string();
        let e_fifo = jail.validate_file(&outside_fifo).unwrap_err().to_string();
        let e_devnull = jail
            .validate_file(Path::new("/dev/null"))
            .unwrap_err()
            .to_string();

        // 围栏外无论存在文件、不存在文件、目录、FIFO 还是 /dev/null，均返回完全一致的通用越权错误，无 oracle 且无路径泄露
        assert_eq!(e_file, e_missing);
        assert_eq!(e_file, e_dir);
        assert_eq!(e_file, e_fifo);
        assert_eq!(e_file, e_devnull);
        assert!(e_file.contains("路径越权"));
        assert!(!e_file.contains("outside"));
    }
}
