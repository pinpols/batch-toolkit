use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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
        Self::with_capacity(target_path, DEFAULT_BUF_CAPACITY)
    }

    pub fn with_capacity(target_path: &Path, capacity: usize) -> io::Result<Self> {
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
        let file = File::create(&tmp_path)?;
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

    /// 刷盘并原子替换目标路径（Windows 下若目标已存在会先安全替换）。
    pub fn commit(mut self) -> io::Result<()> {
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
}
