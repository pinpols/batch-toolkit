use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// 进度回调默认字节步长（4 MiB），避免高频 IPC 刷屏。
const PROGRESS_BYTE_INTERVAL: u64 = 4 * 1024 * 1024;
/// 进度回调默认时间间隔（80 ms）。
const PROGRESS_TIME_INTERVAL: Duration = Duration::from_millis(80);

/// 跨线程任务取消令牌。
pub type CancelToken = Arc<AtomicBool>;

/// 创建新的取消令牌（默认未取消）。
pub fn new_cancel_token() -> CancelToken {
    Arc::new(AtomicBool::new(false))
}

/// 检查任务是否已被请求取消。
#[inline]
pub fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// 流式长任务的实时进度快照。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgress {
    pub bytes_processed: u64,
    pub total_bytes: u64,
    pub lines_processed: u64,
    pub throughput_mb_s: f64,
    pub done: bool,
}

/// 按字节与时间双阈值节流的进度上报器。
pub struct ProgressEmitter<F>
where
    F: FnMut(TaskProgress),
{
    total_bytes: u64,
    started_at: Instant,
    last_emit_at: Instant,
    last_emit_bytes: u64,
    callback: F,
}

impl<F> ProgressEmitter<F>
where
    F: FnMut(TaskProgress),
{
    pub fn new(total_bytes: u64, callback: F) -> Self {
        let now = Instant::now();
        Self {
            total_bytes,
            started_at: now,
            last_emit_at: now,
            last_emit_bytes: 0,
            callback,
        }
    }

    /// 尝试按节流阈值上报一次中间进度。
    pub fn maybe_emit(&mut self, bytes_processed: u64, lines_processed: u64) {
        let now = Instant::now();
        let bytes_delta = bytes_processed.saturating_sub(self.last_emit_bytes);
        if bytes_delta < PROGRESS_BYTE_INTERVAL
            && now.duration_since(self.last_emit_at) < PROGRESS_TIME_INTERVAL
        {
            return;
        }
        self.emit_now(bytes_processed, lines_processed, false, now);
    }

    /// 任务结束时强制上报最终进度（`done = true`）。
    pub fn finish(&mut self, bytes_processed: u64, lines_processed: u64) {
        self.emit_now(bytes_processed, lines_processed, true, Instant::now());
    }

    /// 计算自任务开始以来的毫秒耗时与平均吞吐（MB/s）。
    pub fn elapsed_and_throughput(&self, bytes_processed: u64) -> (u64, f64) {
        let elapsed = self.started_at.elapsed();
        let elapsed_ms = elapsed.as_millis() as u64;
        let secs = elapsed.as_secs_f64();
        let throughput = if secs > 0.0 {
            (bytes_processed as f64 / (1024.0 * 1024.0)) / secs
        } else {
            0.0
        };
        (elapsed_ms, (throughput * 100.0).round() / 100.0)
    }

    fn emit_now(&mut self, bytes_processed: u64, lines_processed: u64, done: bool, now: Instant) {
        let (_, throughput_mb_s) = self.elapsed_and_throughput(bytes_processed);
        self.last_emit_at = now;
        self.last_emit_bytes = bytes_processed;
        (self.callback)(TaskProgress {
            bytes_processed,
            total_bytes: self.total_bytes,
            lines_processed,
            throughput_mb_s,
            done,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_token_reflects_flag_changes() {
        let token = new_cancel_token();
        assert!(!is_cancelled(Some(&token)));
        token.store(true, Ordering::Relaxed);
        assert!(is_cancelled(Some(&token)));
        assert!(!is_cancelled(None));
    }

    #[test]
    fn emitter_always_emits_finish_event() {
        let mut events = Vec::new();
        let mut emitter = ProgressEmitter::new(1024, |ev| events.push(ev));
        emitter.maybe_emit(128, 2);
        emitter.finish(1024, 16);
        assert!(!events.is_empty());
        let last = events.last().unwrap();
        assert!(last.done);
        assert_eq!(last.bytes_processed, 1024);
        assert_eq!(last.lines_processed, 16);
    }
}
