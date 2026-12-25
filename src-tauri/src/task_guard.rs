use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use batch_toolkit_core::{new_cancel_token, CancelToken};

/// 受控阻塞任务并发信号量（纯 std 实现，无额外 crate 依赖），避免多菜单并发打爆 CPU 与磁盘队列。
struct TaskLimiter {
    max_concurrent: usize,
    running: Mutex<usize>,
    available: Condvar,
}

impl TaskLimiter {
    fn new(max_concurrent: usize) -> Self {
        Self {
            max_concurrent: max_concurrent.max(1),
            running: Mutex::new(0),
            available: Condvar::new(),
        }
    }

    /// 阻塞等待可用槽位；排队期间每 80ms 轮询取消令牌，确保用户取消排队任务 < 100ms 响应。
    fn acquire(self: &Arc<Self>, cancel: &CancelToken) -> Result<TaskPermit, String> {
        let mut guard = self
            .running
            .lock()
            .map_err(|_| "任务调度器状态异常".to_string())?;
        while *guard >= self.max_concurrent {
            if cancel.load(Ordering::Relaxed) {
                return Err("任务已被用户取消".to_string());
            }
            let (next_guard, _) = self
                .available
                .wait_timeout(guard, Duration::from_millis(80))
                .map_err(|_| "任务调度器等待异常".to_string())?;
            guard = next_guard;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("任务已被用户取消".to_string());
        }
        *guard += 1;
        Ok(TaskPermit {
            limiter: Arc::clone(self),
        })
    }
}

struct TaskPermit {
    limiter: Arc<TaskLimiter>,
}

impl Drop for TaskPermit {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.limiter.running.lock() {
            *guard = guard.saturating_sub(1);
            self.limiter.available.notify_one();
        }
    }
}

/// 并发写路径互斥守卫：防止两个并发任务同时覆盖同一个输出文件。
struct OutputPathGuard {
    registry: Arc<Mutex<HashSet<String>>>,
    locked_paths: Vec<String>,
}

impl OutputPathGuard {
    fn acquire(registry: &Arc<Mutex<HashSet<String>>>, paths: &[&str]) -> Result<Self, String> {
        let mut normalized = Vec::new();
        for raw in paths {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = normalize_path_key(trimmed);
            if !normalized.contains(&key) {
                normalized.push(key);
            }
        }
        if normalized.is_empty() {
            return Ok(Self {
                registry: Arc::clone(registry),
                locked_paths: Vec::new(),
            });
        }

        let mut active = registry
            .lock()
            .map_err(|_| "输出路径锁状态异常".to_string())?;
        for path in &normalized {
            if active.contains(path) {
                return Err(format!(
                    "输出路径正被另一个运行中的任务占用，请更换输出位置或等待其完成：{path}"
                ));
            }
        }
        for path in &normalized {
            active.insert(path.clone());
        }

        Ok(Self {
            registry: Arc::clone(registry),
            locked_paths: normalized,
        })
    }
}

impl Drop for OutputPathGuard {
    fn drop(&mut self) {
        if self.locked_paths.is_empty() {
            return;
        }
        if let Ok(mut active) = self.registry.lock() {
            for path in &self.locked_paths {
                active.remove(path);
            }
        }
    }
}

fn normalize_path_key(raw: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        raw.replace('/', "\\").to_ascii_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        raw.to_string()
    }
}

/// 统一管理所有后台长任务的取消令牌、最大并发槽位与输出路径写互斥。
pub struct TaskRegistry {
    tokens: Mutex<HashMap<String, CancelToken>>,
    limiter: Arc<TaskLimiter>,
    outputs: Arc<Mutex<HashSet<String>>>,
}

impl Default for TaskRegistry {
    fn default() -> Self {
        let max_concurrent = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(2)
            .clamp(2, 4);
        Self {
            tokens: Mutex::new(HashMap::new()),
            limiter: Arc::new(TaskLimiter::new(max_concurrent)),
            outputs: Arc::new(Mutex::new(HashSet::new())),
        }
    }
}

impl TaskRegistry {
    fn register(&self, task_id: &str) -> CancelToken {
        let token = new_cancel_token();
        if let Ok(mut map) = self.tokens.lock() {
            map.insert(task_id.to_string(), token.clone());
        }
        token
    }

    pub fn cancel(&self, task_id: &str) -> bool {
        if let Ok(map) = self.tokens.lock() {
            if let Some(token) = map.get(task_id) {
                token.store(true, Ordering::Relaxed);
                return true;
            }
        }
        false
    }

    fn remove(&self, task_id: &str) {
        if let Ok(mut map) = self.tokens.lock() {
            map.remove(task_id);
        }
    }

    /// 在受控并发槽位与输出路径互斥保护下执行后台阻塞任务，自动清理令牌与锁。
    pub async fn run_guarded<T, E, F>(
        &self,
        task_id: &str,
        output_paths: &[&str],
        work: F,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        E: std::fmt::Display + Send + 'static,
        F: FnOnce(&CancelToken) -> Result<T, E> + Send + 'static,
    {
        let output_guard = OutputPathGuard::acquire(&self.outputs, output_paths)?;
        let cancel = self.register(task_id);
        let limiter = Arc::clone(&self.limiter);

        let joined = tauri::async_runtime::spawn_blocking(move || {
            let _output_guard = output_guard;
            let _permit = limiter.acquire(&cancel)?;
            work(&cancel).map_err(|e| e.to_string())
        })
        .await;

        self.remove(task_id);
        joined.map_err(|e| format!("任务执行异常: {e}"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_path_guard_blocks_duplicate_and_releases_on_drop() {
        let reg = Arc::new(Mutex::new(HashSet::new()));
        let g1 = OutputPathGuard::acquire(&reg, &["/tmp/a.csv"]).unwrap();
        let conflict = OutputPathGuard::acquire(&reg, &["/tmp/a.csv"]);
        assert!(conflict.is_err());
        drop(g1);
        assert!(OutputPathGuard::acquire(&reg, &["/tmp/a.csv"]).is_ok());
    }

    #[test]
    fn task_limiter_cancels_cleanly_while_waiting() {
        let limiter = Arc::new(TaskLimiter::new(1));
        let c1 = new_cancel_token();
        let _p1 = limiter.acquire(&c1).unwrap();

        let c2 = new_cancel_token();
        let c2_clone = c2.clone();
        let limiter_clone = Arc::clone(&limiter);
        let handle = std::thread::spawn(move || limiter_clone.acquire(&c2_clone).map(|_| ()));
        std::thread::sleep(Duration::from_millis(30));
        c2.store(true, Ordering::Relaxed);
        let res = handle.join().unwrap();
        assert!(res.is_err());
    }
}
