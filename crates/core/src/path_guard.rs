//! Core 层统一输入/输出路径安全守卫：
//! 防止相对路径、符号链接、硬链接或多输出参数指向同一文件导致静默清空或损坏原文件。

use std::fs;
use std::path::{Path, PathBuf};

use crate::inspect::InspectError;

#[derive(Debug, Clone, PartialEq, Eq)]
enum PathIdentity {
    #[cfg(unix)]
    UnixInode {
        dev: u64,
        ino: u64,
    },
    Normalized(String),
}

fn resolve_identity(path: &Path) -> PathIdentity {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // fs::metadata 自动穿透符号链接，且硬链接共享相同的 (dev, ino)
        if let Ok(meta) = fs::metadata(path) {
            return PathIdentity::UnixInode {
                dev: meta.dev(),
                ino: meta.ino(),
            };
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

/// 校验所有输入路径与输出路径互不冲突，且多个输出路径之间也不冲突。
pub fn ensure_distinct_io_paths(inputs: &[&Path], outputs: &[&Path]) -> Result<(), InspectError> {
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

        // 硬链接与符号链接拦截（Unix 通过 (dev, ino) 识别同一物理文件实体）
        #[cfg(unix)]
        {
            let hard = dir.path().join("src_hard.csv");
            if fs::hard_link(&src, &hard).is_ok() {
                assert!(ensure_distinct_io_paths(&[&src], &[&hard]).is_err());
            }
            let sym = dir.path().join("src_sym.csv");
            std::os::unix::fs::symlink(&src, &sym).unwrap();
            assert!(ensure_distinct_io_paths(&[&src], &[&sym]).is_err());
        }
    }
}
