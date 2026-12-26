use std::env;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use batch_toolkit_core::RenameJournalEntry;
use serde::{Deserialize, Serialize};

const MAX_HISTORY_RECORDS: usize = 300;
const TRIM_THRESHOLD_LINES: usize = 400;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskHistoryRecord {
    pub id: String,
    pub timestamp_ms: u64,
    pub module: String,
    pub label: String,
    pub status: String,
    pub input_path: Option<String>,
    pub output_path: Option<String>,
    pub duration_ms: u64,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InterruptedTask {
    pub task_id: String,
    pub module: String,
    pub label: String,
    pub file_path: Option<String>,
    pub started_at_ms: u64,
}

/// 纯 Rust 零外部数据库依赖的本地状态目录（`~/.ottok` 或 `%LOCALAPPDATA%\OttoK`）：
/// 维护 `history.jsonl` 任务执行台账与 `session-recovery.json` 异常中断恢复点。
pub struct LocalHistoryStore {
    base_dir: PathBuf,
    lock: Mutex<()>,
}

impl Default for LocalHistoryStore {
    fn default() -> Self {
        Self::new(resolve_data_dir())
    }
}

impl LocalHistoryStore {
    pub fn new(base_dir: PathBuf) -> Self {
        Self {
            base_dir,
            lock: Mutex::new(()),
        }
    }

    fn history_path(&self) -> PathBuf {
        self.base_dir.join("history.jsonl")
    }

    fn recovery_path(&self) -> PathBuf {
        self.base_dir.join("session-recovery.json")
    }

    fn ensure_dir(&self) -> Result<(), String> {
        fs::create_dir_all(&self.base_dir).map_err(|e| format!("无法创建本地数据目录: {e}"))
    }

    pub fn append_history(&self, record: &TaskHistoryRecord) -> Result<(), String> {
        let _guard = self.lock.lock().map_err(|_| "历史存储锁异常".to_string())?;
        self.ensure_dir()?;
        let path = self.history_path();
        let line = serde_json::to_string(record).map_err(|e| format!("序列化历史记录失败: {e}"))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("写入历史台账失败: {e}"))?;
        writeln!(file, "{line}").map_err(|e| format!("写入历史台账失败: {e}"))?;
        drop(file);

        // 超过阈值时原子裁剪为最近 MAX_HISTORY_RECORDS 条，防止长期无限膨胀
        if let Ok(records) = read_jsonl_tolerant(&path) {
            if records.len() > TRIM_THRESHOLD_LINES {
                let keep_from = records.len().saturating_sub(MAX_HISTORY_RECORDS);
                let _ = write_jsonl_atomic(&path, &records[keep_from..]);
            }
        }
        Ok(())
    }

    pub fn list_history(&self, limit: usize) -> Result<Vec<TaskHistoryRecord>, String> {
        let _guard = self.lock.lock().map_err(|_| "历史存储锁异常".to_string())?;
        let path = self.history_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let mut records = read_jsonl_tolerant(&path)?;
        records.reverse();
        records.truncate(limit.clamp(1, MAX_HISTORY_RECORDS));
        Ok(records)
    }

    pub fn clear_history(&self) -> Result<(), String> {
        let _guard = self.lock.lock().map_err(|_| "历史存储锁异常".to_string())?;
        let path = self.history_path();
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("清空历史记录失败: {e}"))?;
        }
        Ok(())
    }

    /// 原子同步当前正在执行的任务列表；若应用异常崩溃或强杀，下次启动即可恢复提示。
    pub fn sync_active_tasks(&self, tasks: &[InterruptedTask]) -> Result<(), String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "恢复点存储锁异常".to_string())?;
        let path = self.recovery_path();
        if tasks.is_empty() {
            if path.exists() {
                let _ = fs::remove_file(&path);
            }
            return Ok(());
        }
        self.ensure_dir()?;
        let json =
            serde_json::to_string_pretty(tasks).map_err(|e| format!("序列化恢复状态失败: {e}"))?;
        write_bytes_atomic(&path, json.as_bytes())
    }

    /// 启动时读取并消费上次异常中断留下的未完成任务清单。
    pub fn take_interrupted_tasks(&self) -> Result<Vec<InterruptedTask>, String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "恢复点存储锁异常".to_string())?;
        let path = self.recovery_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&path).unwrap_or_default();
        let _ = fs::remove_file(&path);
        let parsed = serde_json::from_str::<Vec<InterruptedTask>>(&raw).unwrap_or_default();
        Ok(parsed)
    }

    fn rename_journal_path(&self) -> PathBuf {
        self.base_dir.join("rename-journal.json")
    }

    /// 原子持久化最近一次批量重命名回滚日志，支持关闭重启后依然可一键撤销。
    pub fn save_rename_journal(&self, entries: &[RenameJournalEntry]) -> Result<(), String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "重命名日志存储锁异常".to_string())?;
        let path = self.rename_journal_path();
        if entries.is_empty() {
            if path.exists() {
                let _ = fs::remove_file(&path);
            }
            return Ok(());
        }
        self.ensure_dir()?;
        let json = serde_json::to_string_pretty(entries)
            .map_err(|e| format!("序列化重命名回滚日志失败: {e}"))?;
        write_bytes_atomic(&path, json.as_bytes())
    }

    /// 读取上次持久化的批量重命名回滚日志。
    pub fn load_rename_journal(&self) -> Result<Vec<RenameJournalEntry>, String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "重命名日志存储锁异常".to_string())?;
        let path = self.rename_journal_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&path).unwrap_or_default();
        Ok(serde_json::from_str::<Vec<RenameJournalEntry>>(&raw).unwrap_or_default())
    }

    /// 清空批量重命名回滚日志（撤销成功后调用）。
    pub fn clear_rename_journal(&self) -> Result<(), String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "重命名日志存储锁异常".to_string())?;
        let path = self.rename_journal_path();
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        Ok(())
    }
}

pub fn resolve_data_dir_pub() -> PathBuf {
    resolve_data_dir()
}

fn resolve_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("OttoK");
        }
    }
    if let Ok(home) = env::var("HOME") {
        return PathBuf::from(home).join(".ottok");
    }
    env::temp_dir().join("ottok-data")
}

fn read_jsonl_tolerant(path: &Path) -> Result<Vec<TaskHistoryRecord>, String> {
    let file = fs::File::open(path).map_err(|e| format!("读取历史台账失败: {e}"))?;
    let reader = BufReader::new(file);
    let mut records = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // 容错跳过异常断电导致的残缺尾行
        if let Ok(rec) = serde_json::from_str::<TaskHistoryRecord>(trimmed) {
            records.push(rec);
        }
    }
    Ok(records)
}

fn write_jsonl_atomic(path: &Path, records: &[TaskHistoryRecord]) -> Result<(), String> {
    let mut buf = String::new();
    for rec in records {
        if let Ok(line) = serde_json::to_string(rec) {
            buf.push_str(&line);
            buf.push('\n');
        }
    }
    write_bytes_atomic(path, buf.as_bytes())
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("写入临时状态文件失败: {e}"))?;
    #[cfg(target_os = "windows")]
    {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
    fs::rename(&tmp, path).map_err(|e| format!("原子提交状态文件失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> LocalHistoryStore {
        let dir = env::temp_dir().join(format!("ottok-hist-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        LocalHistoryStore::new(dir)
    }

    #[test]
    fn appends_lists_and_skips_corrupted_jsonl_lines() {
        let store = temp_store("jsonl");
        let rec = TaskHistoryRecord {
            id: "t-1".to_string(),
            timestamp_ms: 1700000000000,
            module: "inspect".to_string(),
            label: "文件预检".to_string(),
            status: "success".to_string(),
            input_path: Some("/tmp/a.csv".to_string()),
            output_path: None,
            duration_ms: 42,
            summary: "巡检通过".to_string(),
        };
        store.append_history(&rec).unwrap();
        // 模拟断电写入的一行残缺 JSON
        let mut f = OpenOptions::new()
            .append(true)
            .open(store.history_path())
            .unwrap();
        writeln!(f, "{{\"broken_half_line").unwrap();
        drop(f);

        let list = store.list_history(20).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "t-1");

        store.clear_history().unwrap();
        assert!(store.list_history(20).unwrap().is_empty());
        let _ = fs::remove_dir_all(&store.base_dir);
    }

    #[test]
    fn saves_and_takes_interrupted_tasks_once() {
        let store = temp_store("recovery");
        let tasks = vec![InterruptedTask {
            task_id: "t-99".to_string(),
            module: "transform".to_string(),
            label: "流式转码".to_string(),
            file_path: Some("/tmp/gbk.csv".to_string()),
            started_at_ms: 1700000000000,
        }];
        store.sync_active_tasks(&tasks).unwrap();
        let taken = store.take_interrupted_tasks().unwrap();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].task_id, "t-99");
        // 第二次读取应已清空
        assert!(store.take_interrupted_tasks().unwrap().is_empty());
        let _ = fs::remove_dir_all(&store.base_dir);
    }
}
