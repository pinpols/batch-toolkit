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
}
