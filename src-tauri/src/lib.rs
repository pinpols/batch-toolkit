use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

use batch_toolkit_core::{
    clean_file_with_progress, generate_chk_file_with_progress, generate_mock_file_with_progress,
    inspect_file_with_progress, mask_file_with_progress, merge_files_with_progress,
    new_cancel_token, normalize_file_with_progress, preview_lines_with_index, preview_tail,
    reconcile_files_with_progress, search_file_with_progress, sniff_file, split_file_with_progress,
    validate_rules_with_progress, verify_chk_file_with_progress,
    verify_directory_chk_with_progress, CancelToken, ChkGenerateOptions, ChkManifest,
    ChkVerifyResult, CleanFileReport, DirectoryChkVerifyReport, FileInspectOptions,
    FileInspectReport, FilePreview, FileSearchOptions, FileSearchReport, FileSniffResult,
    MaskOptions, MaskReport, MergeOptions, MergeReport, MockGenerateOptions, MockGenerateReport,
    NormalizeOptions, NormalizeReport, ReconcileOptions, ReconcileReport, RulesValidateOptions,
    RulesValidateReport, SparseLineIndex, SplitOptions, SplitReport, TaskProgress,
};
use tauri::ipc::Channel;
use tauri::State;

/// 管理所有运行中长任务的取消令牌，确保点击取消后 < 200ms 安全中止。
#[derive(Default)]
struct TaskRegistry {
    tokens: Mutex<HashMap<String, CancelToken>>,
}

impl TaskRegistry {
    fn register(&self, task_id: &str) -> CancelToken {
        let token = new_cancel_token();
        if let Ok(mut map) = self.tokens.lock() {
            map.insert(task_id.to_string(), token.clone());
        }
        token
    }

    fn cancel(&self, task_id: &str) -> bool {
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
}

/// 缓存最近巡检文件的稀疏行偏移索引，支持大文件毫秒级随机跳行预览。
#[derive(Default)]
struct SparseIndexCache {
    entries: Mutex<HashMap<String, SparseLineIndex>>,
}

impl SparseIndexCache {
    fn put(&self, path: String, index: SparseLineIndex) {
        if let Ok(mut map) = self.entries.lock() {
            // 最多保留 8 个文件的索引，防止长时间运行内存累积
            if map.len() >= 8 && !map.contains_key(&path) {
                if let Some(first_key) = map.keys().next().cloned() {
                    map.remove(&first_key);
                }
            }
            map.insert(path, index);
        }
    }

    fn get(&self, path: &str) -> Option<SparseLineIndex> {
        self.entries
            .lock()
            .ok()
            .and_then(|map| map.get(path).cloned())
    }
}

#[tauri::command]
async fn cmd_sniff_file(path: String) -> Result<FileSniffResult, String> {
    tauri::async_runtime::spawn_blocking(move || sniff_file(&PathBuf::from(path)))
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_inspect_file(
    task_id: String,
    path: String,
    options: FileInspectOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
    index_cache: State<'_, SparseIndexCache>,
) -> Result<FileInspectReport, String> {
    let cancel = registry.register(&task_id);
    let path_clone = path.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        inspect_file_with_progress(&PathBuf::from(&path_clone), &options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);

    let (report, sparse_index) = res
        .map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())?;
    index_cache.put(path, sparse_index);
    Ok(report)
}

#[tauri::command]
async fn cmd_validate_rules(
    task_id: String,
    path: String,
    options: RulesValidateOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<RulesValidateReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        validate_rules_with_progress(&PathBuf::from(path), &options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_generate_chk(
    task_id: String,
    path: String,
    options: ChkGenerateOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<(String, ChkManifest), String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        generate_chk_file_with_progress(&PathBuf::from(path), &options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map(|(p, m)| (p.display().to_string(), m))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_verify_chk(
    task_id: String,
    path: String,
    chk_path: Option<String>,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<ChkVerifyResult, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        let chk = chk_path.map(PathBuf::from);
        verify_chk_file_with_progress(&PathBuf::from(path), chk.as_deref(), Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_verify_directory_chk(
    task_id: String,
    dir: String,
    registry: State<'_, TaskRegistry>,
) -> Result<DirectoryChkVerifyReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        verify_directory_chk_with_progress(&PathBuf::from(dir), Some(&cancel))
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_preview_lines(
    path: String,
    start_line: u64,
    limit: usize,
    index_cache: State<'_, SparseIndexCache>,
) -> Result<FilePreview, String> {
    let cached = index_cache.get(&path);
    tauri::async_runtime::spawn_blocking(move || {
        preview_lines_with_index(&PathBuf::from(path), start_line, limit, cached.as_ref())
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_preview_tail(
    path: String,
    limit: usize,
    index_cache: State<'_, SparseIndexCache>,
) -> Result<FilePreview, String> {
    let known_total = index_cache.get(&path).map(|idx| idx.total_lines);
    tauri::async_runtime::spawn_blocking(move || {
        preview_tail(&PathBuf::from(path), limit, known_total)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_search_file(
    task_id: String,
    path: String,
    options: FileSearchOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<FileSearchReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        search_file_with_progress(&PathBuf::from(path), &options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_clean_file(
    task_id: String,
    path: String,
    clean_path: String,
    bad_path: String,
    options: FileInspectOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<CleanFileReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        clean_file_with_progress(
            &PathBuf::from(path),
            &PathBuf::from(clean_path),
            &PathBuf::from(bad_path),
            &options,
            Some(&cancel),
            |p| {
                let _ = on_progress.send(p);
            },
        )
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_normalize_file(
    task_id: String,
    path: String,
    options: NormalizeOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<NormalizeReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        normalize_file_with_progress(&PathBuf::from(path), &options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_split_file(
    task_id: String,
    path: String,
    options: SplitOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<SplitReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        split_file_with_progress(&PathBuf::from(path), &options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_merge_files(
    task_id: String,
    options: MergeOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<MergeReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        merge_files_with_progress(&options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_reconcile_files(
    task_id: String,
    left_path: String,
    right_path: String,
    options: ReconcileOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<ReconcileReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        reconcile_files_with_progress(
            &PathBuf::from(left_path),
            &PathBuf::from(right_path),
            &options,
            Some(&cancel),
            |p| {
                let _ = on_progress.send(p);
            },
        )
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_mask_file(
    task_id: String,
    path: String,
    options: MaskOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<MaskReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        mask_file_with_progress(&PathBuf::from(path), &options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_generate_mock(
    task_id: String,
    options: MockGenerateOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<MockGenerateReport, String> {
    let cancel = registry.register(&task_id);
    let res = tauri::async_runtime::spawn_blocking(move || {
        generate_mock_file_with_progress(&options, Some(&cancel), |p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    registry.remove(&task_id);
    res.map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_cancel_task(task_id: String, registry: State<'_, TaskRegistry>) -> bool {
    registry.cancel(&task_id)
}

#[tauri::command]
async fn cmd_write_text_file(path: String, content: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || fs::write(&path, content))
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| format!("写出文件失败: {e}"))
}

#[tauri::command]
fn cmd_set_window_theme(window: tauri::WebviewWindow, mode: String) -> Result<(), String> {
    let target = match mode.as_str() {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    };
    window
        .set_theme(target)
        .map_err(|e| format!("切换窗口标题栏主题失败: {e}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(TaskRegistry::default())
        .manage(SparseIndexCache::default())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            cmd_sniff_file,
            cmd_inspect_file,
            cmd_validate_rules,
            cmd_generate_chk,
            cmd_verify_chk,
            cmd_verify_directory_chk,
            cmd_preview_lines,
            cmd_preview_tail,
            cmd_search_file,
            cmd_clean_file,
            cmd_normalize_file,
            cmd_split_file,
            cmd_merge_files,
            cmd_reconcile_files,
            cmd_mask_file,
            cmd_generate_mock,
            cmd_cancel_task,
            cmd_write_text_file,
            cmd_set_window_theme,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run OttoK");
}
