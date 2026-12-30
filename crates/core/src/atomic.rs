use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::inspect::InspectError;
use crate::path_guard::ensure_distinct_io_paths;

const DEFAULT_BUF_CAPACITY: usize = 256 * 1024;
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// 原子输出文件守卫：写入同目录临时文件，成功时 `commit()` 刷盘并原子重命名；
/// 若中途取消、报错或进程异常丢弃，则自动删除临时文件，绝不破坏已有目标文件或残留半截脏文件。
pub struct AtomicOutputFile {
    target_path: PathBuf,
    tmp_path: PathBuf,
    writer: Option<BufWriter<File>>,
    committed: bool,
}

impl AtomicOutputFile {
    pub fn create(target_path: &Path) -> io::Result<Self> {
        Self::with_capacity_and_mode(target_path, DEFAULT_BUF_CAPACITY, None)
    }

    /// 以显式 Unix 权限位（如 `0o600`）在临时文件创建阶段直接设权，避免先 `0644` 再 `chmod` 的短暂权限暴露窗口。
    pub fn create_with_mode(target_path: &Path, unix_mode: Option<u32>) -> io::Result<Self> {
        Self::with_capacity_and_mode(target_path, DEFAULT_BUF_CAPACITY, unix_mode)
    }

    pub fn with_capacity(target_path: &Path, capacity: usize) -> io::Result<Self> {
        Self::with_capacity_and_mode(target_path, capacity, None)
    }

    pub fn with_capacity_and_mode(
        target_path: &Path,
        capacity: usize,
        unix_mode: Option<u32>,
    ) -> io::Result<Self> {
        ensure_target_is_replaceable_file_io(target_path)?;
        if let Some(parent) = target_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let file_name = target_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let tmp_name = format!(".{file_name}.ottok.{}.{seq}.tmp", std::process::id());
        let tmp_path = match target_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
            _ => PathBuf::from(tmp_name),
        };
        let mut open_opts = OpenOptions::new();
        open_opts.write(true).create_new(true);
        #[cfg(unix)]
        if let Some(mode) = unix_mode {
            open_opts.mode(mode & 0o777);
        }
        #[cfg(not(unix))]
        let _ = unix_mode;
        let file = open_opts.open(&tmp_path)?;
        Ok(Self {
            target_path: target_path.to_path_buf(),
            tmp_path,
            writer: Some(BufWriter::with_capacity(capacity, file)),
            committed: false,
        })
    }

    /// 获取底层带缓冲写入器。
    pub fn writer_mut(&mut self) -> io::Result<&mut BufWriter<File>> {
        self.writer
            .as_mut()
            .ok_or_else(|| io::Error::other("原子输出文件已提交"))
    }

    /// 仅刷盘并关闭临时文件句柄，暂不替换目标路径，交由 `OutputTransaction` 统一提交。
    pub fn finish_staged(mut self) -> io::Result<StagedFile> {
        if let Some(mut writer) = self.writer.take() {
            writer.flush()?;
            drop(writer);
        }
        self.committed = true;
        Ok(StagedFile {
            tmp_path: self.tmp_path.clone(),
            target_path: self.target_path.clone(),
            committed: false,
        })
    }

    /// 刷盘并原子替换目标路径（拒绝覆盖目录/特殊文件；Windows 下先安全备份再替换）。
    pub fn commit(mut self) -> io::Result<()> {
        ensure_target_is_replaceable_file_io(&self.target_path)?;
        if let Some(mut writer) = self.writer.take() {
            writer.flush()?;
            // 显式关闭文件句柄，确保 Windows 下 rename 不会因句柄占用失败
            drop(writer);
        }
        #[cfg(target_os = "windows")]
        {
            // Windows 下先将已有目标移至同目录备份临时名，避免「先删后移」失败时丢原文件
            if self.target_path.exists() {
                let bak_name = format!(
                    ".{}.ottok.bak.{}.tmp",
                    self.target_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("target"),
                    std::process::id()
                );
                let bak_path = match self.target_path.parent() {
                    Some(parent) if !parent.as_os_str().is_empty() => parent.join(bak_name),
                    _ => PathBuf::from(bak_name),
                };
                fs::rename(&self.target_path, &bak_path)?;
                match fs::rename(&self.tmp_path, &self.target_path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&bak_path);
                        self.committed = true;
                        return Ok(());
                    }
                    Err(err) => {
                        let _ = fs::rename(&bak_path, &self.target_path);
                        return Err(err);
                    }
                }
            }
        }
        fs::rename(&self.tmp_path, &self.target_path)?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for AtomicOutputFile {
    fn drop(&mut self) {
        if !self.committed {
            // 先释放文件句柄再删除临时文件
            let _ = self.writer.take();
            let _ = fs::remove_file(&self.tmp_path);
        }
    }
}

/// 已完成写入与刷盘、待事务统一提交的暂存输出文件；未提交离开作用域时自动清理临时文件。
pub struct StagedFile {
    tmp_path: PathBuf,
    target_path: PathBuf,
    committed: bool,
}

impl StagedFile {
    /// 将外部临时目录中已写毕关闭的文件注册为事务暂存项。
    pub fn from_existing_temp(tmp_path: PathBuf, target_path: PathBuf) -> Self {
        Self {
            tmp_path,
            target_path,
            committed: false,
        }
    }

    pub fn tmp_path(&self) -> &Path {
        &self.tmp_path
    }

    pub fn target_path(&self) -> &Path {
        &self.target_path
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.tmp_path);
        }
    }
}

/// 多文件输出原子事务：
/// 1. 统一执行全部输入 × 全部输出（含硬链接/软链接/多输出互撞）路径守卫校验；
/// 2. 先将所有已存在的旧目标文件移至同目录备份名；
/// 3. 批量将临时文件落位至最终目标；任一步骤失败均完整恢复全部旧目标并清理临时文件。
pub struct OutputTransaction;

impl OutputTransaction {
    pub fn commit(inputs: &[&Path], mut staged: Vec<StagedFile>) -> Result<(), InspectError> {
        if staged.is_empty() {
            return Ok(());
        }
        let target_refs: Vec<&Path> = staged.iter().map(|s| s.target_path.as_path()).collect();
        ensure_distinct_io_paths(inputs, &target_refs)?;

        // 预检：在触碰任何磁盘目标前，严禁目标路径为已有目录或特殊文件（FIFO/socket/设备等）
        for item in &staged {
            ensure_target_is_replaceable_file(&item.target_path)?;
        }

        // 阶段 A：仅对已存在的普通目标文件做同目录备份，确保失败时可 100% 恢复历史内容
        let mut backups: Vec<(PathBuf, PathBuf)> = Vec::new();
        for item in &staged {
            if let Ok(meta) = fs::symlink_metadata(&item.target_path) {
                if !meta.file_type().is_file() {
                    // 二次防线（防止并发 TOCTOU 替换成目录/特殊文件）
                    for (orig, prev_bak) in backups.into_iter().rev() {
                        let _ = fs::rename(&prev_bak, &orig);
                    }
                    return Err(InspectError::InvalidOption(format!(
                        "拒绝覆盖非普通文件目标：{}",
                        item.target_path.display()
                    )));
                }
                let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
                let name = item
                    .target_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("target");
                let bak_name = format!(".{name}.ottok.txbak.{}.{seq}.tmp", std::process::id());
                let bak_path = match item.target_path.parent() {
                    Some(p) if !p.as_os_str().is_empty() => p.join(bak_name),
                    _ => PathBuf::from(bak_name),
                };
                if let Err(source) = fs::rename(&item.target_path, &bak_path) {
                    for (orig, prev_bak) in backups.into_iter().rev() {
                        let _ = fs::rename(&prev_bak, &orig);
                    }
                    return Err(InspectError::Io {
                        path: item.target_path.display().to_string(),
                        source,
                    });
                }
                backups.push((item.target_path.clone(), bak_path));
            }
        }

        // 阶段 B：全部暂存文件落位至最终路径；任一失败则撤回已落位文件并还原所有备份
        let mut committed_targets: Vec<PathBuf> = Vec::with_capacity(staged.len());
        for item in &mut staged {
            if let Some(parent) = item.target_path.parent() {
                if !parent.as_os_str().is_empty() {
                    if let Err(source) = fs::create_dir_all(parent) {
                        rollback_commit(&committed_targets, backups);
                        return Err(InspectError::Io {
                            path: parent.display().to_string(),
                            source,
                        });
                    }
                }
            }
            if let Err(source) = fs::rename(&item.tmp_path, &item.target_path) {
                rollback_commit(&committed_targets, backups);
                return Err(InspectError::Io {
                    path: item.target_path.display().to_string(),
                    source,
                });
            }
            item.committed = true;
            committed_targets.push(item.target_path.clone());
        }

        // 阶段 C：全部落位成功，安全清理旧备份；若备份清理失败则显式上报可恢复路径
        let mut leftover_backups: Vec<String> = Vec::new();
        for (_, bak_path) in backups {
            if let Err(err) = fs::remove_file(&bak_path) {
                if err.kind() != io::ErrorKind::NotFound {
                    leftover_backups.push(format!("{} ({err})", bak_path.display()));
                }
            }
        }
        if !leftover_backups.is_empty() {
            return Err(InspectError::InvalidOption(format!(
                "输出已提交，但旧备份文件清理失败，请手动检查或清理：{}",
                leftover_backups.join("；")
            )));
        }
        Ok(())
    }
}

/// 以显式权限打开或创建跨进程互斥锁文件（拒绝符号链接/目录/特殊文件）。
pub fn open_lock_file_with_mode(lock_path: &Path, unix_mode: Option<u32>) -> io::Result<File> {
    ensure_target_is_replaceable_file_io(lock_path)?;
    if let Some(parent) = lock_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    if let Some(mode) = unix_mode {
        opts.mode(mode & 0o777);
    }
    #[cfg(not(unix))]
    let _ = unix_mode;
    opts.open(lock_path)
}

/// 以 OS 排他方式（`create_new(true)` + 显式权限）创建并写入全新文件；若目标已存在直接返回 `AlreadyExists`，绝不覆盖。
pub fn write_new_file_exclusive_with_mode(
    target_path: &Path,
    bytes: &[u8],
    unix_mode: Option<u32>,
) -> io::Result<()> {
    if let Some(parent) = target_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    if let Some(mode) = unix_mode {
        opts.mode(mode & 0o777);
    }
    #[cfg(not(unix))]
    let _ = unix_mode;
    let mut file = opts.open(target_path)?;
    if let Err(err) = file.write_all(bytes).and_then(|()| file.flush()) {
        drop(file);
        let _ = fs::remove_file(target_path);
        return Err(err);
    }
    Ok(())
}

/// 校验输出目标路径不存在或为可安全替换的普通文件；拒绝覆盖目录、指向目录的符号链接及特殊文件。
pub fn ensure_target_is_replaceable_file(target_path: &Path) -> Result<(), InspectError> {
    match fs::symlink_metadata(target_path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(InspectError::Io {
            path: target_path.display().to_string(),
            source,
        }),
        Ok(meta) => {
            let ft = meta.file_type();
            if ft.is_dir() {
                return Err(InspectError::InvalidOption(format!(
                    "输出目标路径为已有目录，拒绝覆盖：{}",
                    target_path.display()
                )));
            }
            if ft.is_symlink() {
                // 禁止覆盖指向目录或非普通文件的符号链接
                if let Ok(resolved) = fs::metadata(target_path) {
                    if resolved.is_dir() || !resolved.file_type().is_file() {
                        return Err(InspectError::InvalidOption(format!(
                            "输出目标路径为指向目录或特殊文件的符号链接，拒绝覆盖：{}",
                            target_path.display()
                        )));
                    }
                }
                return Err(InspectError::InvalidOption(format!(
                    "输出目标路径为符号链接，拒绝直接覆盖：{}",
                    target_path.display()
                )));
            }
            if !ft.is_file() {
                return Err(InspectError::InvalidOption(format!(
                    "输出目标路径为特殊文件（非普通文件），拒绝覆盖：{}",
                    target_path.display()
                )));
            }
            Ok(())
        }
    }
}

fn ensure_target_is_replaceable_file_io(target_path: &Path) -> io::Result<()> {
    ensure_target_is_replaceable_file(target_path).map_err(|err| match err {
        InspectError::Io { source, .. } => source,
        other => io::Error::new(io::ErrorKind::InvalidInput, other.to_string()),
    })
}

fn rollback_commit(committed_targets: &[PathBuf], backups: Vec<(PathBuf, PathBuf)>) {
    for target in committed_targets.iter().rev() {
        let _ = fs::remove_file(target);
    }
    for (orig, bak_path) in backups.into_iter().rev() {
        let _ = fs::rename(&bak_path, &orig);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn commits_atomically_and_cleans_temp_file() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("result.csv");
        let mut out = AtomicOutputFile::create(&target).unwrap();
        let tmp = out.tmp_path.clone();
        assert!(tmp.exists());
        writeln!(out.writer_mut().unwrap(), "id,val\n1,ok").unwrap();
        out.commit().unwrap();

        assert!(!tmp.exists());
        assert_eq!(fs::read_to_string(&target).unwrap(), "id,val\n1,ok\n");
    }

    #[test]
    fn transaction_refuses_to_overwrite_existing_directory_and_preserves_contents() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("in.csv");
        fs::write(&input, "a\n1\n").unwrap();

        let ok_target = dir.path().join("part1.csv");
        fs::write(&ok_target, "OLD_PART1\n").unwrap();

        let blocking_dir = dir.path().join("part2.csv");
        fs::create_dir_all(&blocking_dir).unwrap();
        let inner = blocking_dir.join("important.txt");
        fs::write(&inner, "DO_NOT_MOVE").unwrap();

        let tmp1 = dir.path().join(".tmp_part1");
        let tmp2 = dir.path().join(".tmp_part2");
        fs::write(&tmp1, "NEW_PART1\n").unwrap();
        fs::write(&tmp2, "NEW_PART2\n").unwrap();

        let err = OutputTransaction::commit(
            &[&input],
            vec![
                StagedFile::from_existing_temp(tmp1.clone(), ok_target.clone()),
                StagedFile::from_existing_temp(tmp2.clone(), blocking_dir.clone()),
            ],
        )
        .unwrap_err();

        assert!(err.to_string().contains("目录"));
        assert!(blocking_dir.is_dir());
        assert_eq!(fs::read_to_string(&inner).unwrap(), "DO_NOT_MOVE");
        assert_eq!(fs::read_to_string(&ok_target).unwrap(), "OLD_PART1\n");
        assert!(!tmp1.exists());
        assert!(!tmp2.exists());
    }

    #[test]
    fn rolls_back_temp_file_on_drop_without_corrupting_existing_target() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("existing.csv");
        fs::write(&target, "original-content").unwrap();

        let tmp = {
            let mut out = AtomicOutputFile::create(&target).unwrap();
            let tmp_path = out.tmp_path.clone();
            writeln!(out.writer_mut().unwrap(), "half-written-dirty").unwrap();
            // 不调用 commit() 直接离开作用域模拟取消或中断
            tmp_path
        };

        assert!(!tmp.exists());
        assert_eq!(fs::read_to_string(&target).unwrap(), "original-content");
    }

    #[test]
    fn output_transaction_preserves_existing_files_when_any_target_conflicts() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("src.csv");
        let existing_p1 = dir.path().join("part1.csv");
        fs::write(&src, "source-data").unwrap();
        fs::write(&existing_p1, "historical-part1").unwrap();

        let mut a1 = AtomicOutputFile::create(&existing_p1).unwrap();
        writeln!(a1.writer_mut().unwrap(), "new-part1").unwrap();
        let s1 = a1.finish_staged().unwrap();

        // 第二个目标直接冲突源文件
        let mut a2 = AtomicOutputFile::create(&src).unwrap();
        writeln!(a2.writer_mut().unwrap(), "new-part2").unwrap();
        let s2 = a2.finish_staged().unwrap();

        assert!(OutputTransaction::commit(&[&src], vec![s1, s2]).is_err());
        assert_eq!(fs::read_to_string(&src).unwrap(), "source-data");
        assert_eq!(
            fs::read_to_string(&existing_p1).unwrap(),
            "historical-part1"
        );
    }
}
