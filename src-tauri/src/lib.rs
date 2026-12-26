mod app_log;
mod cli_installer;
mod deep_link;
mod history;
mod macos_menu;
mod ops_commands;
mod platform_client;
mod task_guard;

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use batch_toolkit_core::{
    clean_file_with_progress, compress_gzip_with_progress, decompress_gzip_with_progress,
    detect_encoding, generate_chk_file_with_progress, generate_mock_file_with_progress,
    infer_schema_template, inspect_directory_with_progress, inspect_file_with_progress,
    inspect_gzip_with_progress, inspect_jsonl_with_progress, mask_file_with_progress,
    merge_files_with_progress, normalize_file_with_progress, preview_lines_with_index,
    preview_tail, profile_file_with_progress, reconcile_files_with_progress,
    run_recipe_with_progress, search_file_with_progress, sniff_file, split_file_with_progress,
    transcode_file_with_progress, validate_rules_with_progress, validate_with_schema_with_progress,
    verify_chk_file_with_progress, verify_directory_chk_with_progress, ChkGenerateOptions,
    ChkManifest, ChkVerifyResult, CleanFileReport, DirectoryChkVerifyReport,
    DirectoryInspectReport, EncodingDetectResult, FileInspectOptions, FileInspectReport,
    FilePreview, FileProfileReport, FileSearchOptions, FileSearchReport, FileSniffResult,
    GzipInspectOptions, GzipInspectReport, GzipTransformReport, JsonlInspectReport, MaskOptions,
    MaskReport, MergeOptions, MergeReport, MockGenerateOptions, MockGenerateReport,
    NormalizeOptions, NormalizeReport, OttokRecipe, OttokSchemaContract, ProfileOptions,
    RecipeRunReport, ReconcileOptions, ReconcileReport, RulesValidateOptions, RulesValidateReport,
    SchemaValidateReport, SparseLineIndex, SplitOptions, SplitReport, TaskProgress,
    TranscodeOptions, TranscodeReport,
};
use cli_installer::{
    get_cli_install_status, install_cli_to_path, uninstall_cli_from_path, CliInstallResult,
    CliInstallStatus,
};
use deep_link::{DeepLinkPayload, InitialDeepLink};
use history::{InterruptedTask, LocalHistoryStore, TaskHistoryRecord};
use platform_client::{
    convert_template_to_schema, PlatformChannelSummary, PlatformClientState,
    PlatformErrorDownloadReport, PlatformFileTemplateSummary, PlatformSessionStatus,
    PlatformUploadReport, PlatformUploadRequest, PlatformUploadTarget,
};
use task_guard::TaskRegistry;
use tauri::ipc::Channel;
use tauri::State;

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
    let path_clone = path.clone();
    let (report, sparse_index) = registry
        .run_guarded(&task_id, &[], move |cancel| {
            inspect_file_with_progress(&PathBuf::from(&path_clone), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await?;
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
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            validate_rules_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_generate_chk(
    task_id: String,
    path: String,
    options: ChkGenerateOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<(String, ChkManifest), String> {
    let (chk_path, manifest) = registry
        .run_guarded(&task_id, &[], move |cancel| {
            generate_chk_file_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await?;
    Ok((chk_path.display().to_string(), manifest))
}

#[tauri::command]
async fn cmd_verify_chk(
    task_id: String,
    path: String,
    chk_path: Option<String>,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<ChkVerifyResult, String> {
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            let chk = chk_path.map(PathBuf::from);
            verify_chk_file_with_progress(&PathBuf::from(path), chk.as_deref(), Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_verify_directory_chk(
    task_id: String,
    dir: String,
    registry: State<'_, TaskRegistry>,
) -> Result<DirectoryChkVerifyReport, String> {
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            verify_directory_chk_with_progress(&PathBuf::from(dir), Some(cancel))
        })
        .await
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
    let out = options.export_path.clone().unwrap_or_default();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            search_file_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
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
    ops_commands::reject_same_source_and_output(&path, &clean_path)?;
    ops_commands::reject_same_source_and_output(&path, &bad_path)?;
    let clean_out = clean_path.clone();
    let bad_out = bad_path.clone();
    registry
        .run_guarded(
            &task_id,
            &[clean_out.as_str(), bad_out.as_str()],
            move |cancel| {
                clean_file_with_progress(
                    &PathBuf::from(path),
                    &PathBuf::from(clean_path),
                    &PathBuf::from(bad_path),
                    &options,
                    Some(cancel),
                    |p| {
                        let _ = on_progress.send(p);
                    },
                )
            },
        )
        .await
}

#[tauri::command]
async fn cmd_normalize_file(
    task_id: String,
    path: String,
    options: NormalizeOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<NormalizeReport, String> {
    ops_commands::reject_same_source_and_output(&path, &options.output_path)?;
    let out = options.output_path.clone();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            normalize_file_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_split_file(
    task_id: String,
    path: String,
    options: SplitOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<SplitReport, String> {
    let out_dir = options.output_dir.clone();
    registry
        .run_guarded(&task_id, &[out_dir.as_str()], move |cancel| {
            split_file_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_merge_files(
    task_id: String,
    options: MergeOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<MergeReport, String> {
    let out = options.output_path.clone();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            merge_files_with_progress(&options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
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
    let out = options.export_diff_path.clone().unwrap_or_default();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            reconcile_files_with_progress(
                &PathBuf::from(left_path),
                &PathBuf::from(right_path),
                &options,
                Some(cancel),
                |p| {
                    let _ = on_progress.send(p);
                },
            )
        })
        .await
}

#[tauri::command]
async fn cmd_mask_file(
    task_id: String,
    path: String,
    options: MaskOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<MaskReport, String> {
    ops_commands::reject_same_source_and_output(&path, &options.output_path)?;
    let out = options.output_path.clone();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            mask_file_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_generate_mock(
    task_id: String,
    options: MockGenerateOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<MockGenerateReport, String> {
    let out = options.output_path.clone();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            generate_mock_file_with_progress(&options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
fn cmd_cancel_task(task_id: String, registry: State<'_, TaskRegistry>) -> bool {
    registry.cancel(&task_id)
}

#[tauri::command]
async fn cmd_detect_encoding(path: String) -> Result<EncodingDetectResult, String> {
    tauri::async_runtime::spawn_blocking(move || detect_encoding(&PathBuf::from(path)))
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_transcode_file(
    task_id: String,
    path: String,
    options: TranscodeOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<TranscodeReport, String> {
    ops_commands::reject_same_source_and_output(&path, &options.output_path)?;
    let out = options.output_path.clone();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            transcode_file_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_inspect_gzip(
    task_id: String,
    path: String,
    options: GzipInspectOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<GzipInspectReport, String> {
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            inspect_gzip_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_compress_gzip(
    task_id: String,
    path: String,
    output_path: String,
    generate_chk: bool,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<GzipTransformReport, String> {
    ops_commands::reject_same_source_and_output(&path, &output_path)?;
    let out = output_path.clone();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            compress_gzip_with_progress(
                &PathBuf::from(path),
                &PathBuf::from(output_path),
                generate_chk,
                Some(cancel),
                |p| {
                    let _ = on_progress.send(p);
                },
            )
        })
        .await
}

#[tauri::command]
async fn cmd_decompress_gzip(
    task_id: String,
    path: String,
    output_path: String,
    generate_chk: bool,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<GzipTransformReport, String> {
    ops_commands::reject_same_source_and_output(&path, &output_path)?;
    let out = output_path.clone();
    registry
        .run_guarded(&task_id, &[out.as_str()], move |cancel| {
            decompress_gzip_with_progress(
                &PathBuf::from(path),
                &PathBuf::from(output_path),
                generate_chk,
                Some(cancel),
                |p| {
                    let _ = on_progress.send(p);
                },
            )
        })
        .await
}

#[tauri::command]
async fn cmd_inspect_jsonl(
    task_id: String,
    path: String,
    max_issues: usize,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<JsonlInspectReport, String> {
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            inspect_jsonl_with_progress(&PathBuf::from(path), max_issues, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_infer_schema(
    path: String,
    delimiter: char,
    csv_quoted: bool,
) -> Result<OttokSchemaContract, String> {
    tauri::async_runtime::spawn_blocking(move || {
        infer_schema_template(&PathBuf::from(path), delimiter, csv_quoted)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_validate_schema(
    task_id: String,
    path: String,
    contract: OttokSchemaContract,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<SchemaValidateReport, String> {
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            validate_with_schema_with_progress(&PathBuf::from(path), &contract, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_profile_file(
    task_id: String,
    path: String,
    options: ProfileOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<FileProfileReport, String> {
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            profile_file_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_inspect_directory(
    task_id: String,
    dir: String,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<DirectoryInspectReport, String> {
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            inspect_directory_with_progress(&PathBuf::from(dir), Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_run_recipe(
    task_id: String,
    path: String,
    output_dir: String,
    recipe: OttokRecipe,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<RecipeRunReport, String> {
    let out_dir = output_dir.clone();
    registry
        .run_guarded(&task_id, &[out_dir.as_str()], move |cancel| {
            run_recipe_with_progress(
                &PathBuf::from(path),
                &PathBuf::from(output_dir),
                &recipe,
                Some(cancel),
                |p| {
                    let _ = on_progress.send(p);
                },
            )
        })
        .await
}

/// 仅用于读取小型配置/契约 JSON 文件（上限 1 MiB，严禁用于读取业务大文件）。
#[tauri::command]
async fn cmd_read_text_file(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let meta = fs::metadata(&path).map_err(|e| format!("无法访问文件: {e}"))?;
        if meta.len() > 1024 * 1024 {
            return Err("配置文件超过 1 MiB 安全上限".to_string());
        }
        fs::read_to_string(&path).map_err(|e| format!("读取文件失败: {e}"))
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_write_text_file(path: String, content: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || fs::write(&path, content))
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| format!("写出文件失败: {e}"))
}

#[tauri::command]
async fn cmd_cli_install_status() -> Result<CliInstallStatus, String> {
    tauri::async_runtime::spawn_blocking(get_cli_install_status)
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_install_cli() -> Result<CliInstallResult, String> {
    tauri::async_runtime::spawn_blocking(install_cli_to_path)
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_uninstall_cli() -> Result<CliInstallResult, String> {
    tauri::async_runtime::spawn_blocking(uninstall_cli_from_path)
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

/// 记录通过系统“打开方式”或命令行启动参数传入的首个文件路径（消费一次即清空）。
#[derive(Default)]
struct InitialLaunchFile {
    path: Mutex<Option<String>>,
}

impl InitialLaunchFile {
    fn from_env_args() -> Self {
        let initial = std::env::args()
            .skip(1)
            .find(|arg| !arg.starts_with('-') && PathBuf::from(arg).is_file());
        Self {
            path: Mutex::new(initial),
        }
    }

    fn take(&self) -> Option<String> {
        self.path.lock().ok().and_then(|mut slot| slot.take())
    }
}

#[tauri::command]
fn cmd_platform_status(state: State<'_, PlatformClientState>) -> PlatformSessionStatus {
    state.status()
}

#[tauri::command]
async fn cmd_platform_login(
    base_url: String,
    username: String,
    password: String,
    state: State<'_, PlatformClientState>,
) -> Result<PlatformSessionStatus, String> {
    let client = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || client.login(&base_url, &username, &password))
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_platform_logout(
    state: State<'_, PlatformClientState>,
) -> Result<PlatformSessionStatus, String> {
    let client = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || client.logout())
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_platform_list_templates(
    state: State<'_, PlatformClientState>,
) -> Result<Vec<PlatformFileTemplateSummary>, String> {
    let client = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || client.list_file_templates())
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
fn cmd_platform_template_to_schema(template: PlatformFileTemplateSummary) -> OttokSchemaContract {
    convert_template_to_schema(&template)
}

#[tauri::command]
async fn cmd_platform_list_upload_targets(
    state: State<'_, PlatformClientState>,
) -> Result<(Vec<PlatformUploadTarget>, Vec<PlatformChannelSummary>), String> {
    let client = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || client.list_upload_targets())
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_platform_upload_chunked(
    task_id: String,
    request: PlatformUploadRequest,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
    platform: State<'_, PlatformClientState>,
) -> Result<PlatformUploadReport, String> {
    let client = platform.inner().clone();
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            client.upload_file_chunked(&request, cancel, |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
async fn cmd_platform_download_errors(
    file_id: i64,
    save_path: String,
    platform: State<'_, PlatformClientState>,
) -> Result<PlatformErrorDownloadReport, String> {
    let client = platform.inner().clone();
    tauri::async_runtime::spawn_blocking(move || client.download_file_errors(file_id, &save_path))
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
fn cmd_list_task_history(
    limit: Option<usize>,
    store: State<'_, LocalHistoryStore>,
) -> Result<Vec<TaskHistoryRecord>, String> {
    store.list_history(limit.unwrap_or(100))
}

#[tauri::command]
fn cmd_append_task_history(
    record: TaskHistoryRecord,
    store: State<'_, LocalHistoryStore>,
) -> Result<(), String> {
    store.append_history(&record)
}

#[tauri::command]
fn cmd_clear_task_history(store: State<'_, LocalHistoryStore>) -> Result<(), String> {
    store.clear_history()
}

#[tauri::command]
fn cmd_sync_active_tasks(
    tasks: Vec<InterruptedTask>,
    store: State<'_, LocalHistoryStore>,
) -> Result<(), String> {
    store.sync_active_tasks(&tasks)
}

#[tauri::command]
fn cmd_take_interrupted_tasks(
    store: State<'_, LocalHistoryStore>,
) -> Result<Vec<InterruptedTask>, String> {
    store.take_interrupted_tasks()
}

#[tauri::command]
fn cmd_take_initial_deep_link(state: State<'_, InitialDeepLink>) -> Option<DeepLinkPayload> {
    state.take()
}

#[tauri::command]
fn cmd_take_initial_file(state: State<'_, InitialLaunchFile>) -> Option<String> {
    state.take()
}

/// 在系统访达（macOS Finder）或资源管理器（Windows Explorer）中定位并高亮指定文件/目录。
#[tauri::command]
async fn cmd_reveal_in_folder(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let target = PathBuf::from(&path);
        if !target.exists() {
            return Err(format!("目标路径不存在: {path}"));
        }
        #[cfg(target_os = "macos")]
        let status = std::process::Command::new("open")
            .arg("-R")
            .arg(&target)
            .status();

        #[cfg(target_os = "windows")]
        let status = if target.is_dir() {
            std::process::Command::new("explorer").arg(&target).status()
        } else {
            std::process::Command::new("explorer")
                .arg(format!("/select,{}", target.display()))
                .status()
        };

        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        let status = {
            let open_dir = if target.is_dir() {
                target.as_path()
            } else {
                target.parent().unwrap_or(target.as_path())
            };
            std::process::Command::new("xdg-open")
                .arg(open_dir)
                .status()
        };

        let status = status.map_err(|e| format!("无法打开系统文件管理器: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            // Windows explorer /select 在部分系统上可能返回非零退出码但已正常打开窗口
            #[cfg(target_os = "windows")]
            {
                Ok(())
            }
            #[cfg(not(target_os = "windows"))]
            {
                Err(format!(
                    "打开系统文件管理器失败（退出码 {:?}）",
                    status.code()
                ))
            }
        }
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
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
    let app_logger = app_log::AppLogger::default();
    app_logger.log(
        "info",
        "startup",
        &format!("OttoK v{} started", env!("CARGO_PKG_VERSION")),
    );
    tauri::Builder::default()
        .manage(TaskRegistry::default())
        .manage(SparseIndexCache::default())
        .manage(InitialLaunchFile::from_env_args())
        .manage(InitialDeepLink::from_env_args())
        .manage(LocalHistoryStore::default())
        .manage(app_logger)
        .manage(PlatformClientState::default())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            macos_menu::install_macos_menu(app)?;
            Ok(())
        })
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
            cmd_detect_encoding,
            cmd_transcode_file,
            cmd_inspect_gzip,
            cmd_compress_gzip,
            cmd_decompress_gzip,
            cmd_inspect_jsonl,
            cmd_infer_schema,
            cmd_validate_schema,
            cmd_profile_file,
            cmd_inspect_directory,
            cmd_run_recipe,
            cmd_read_text_file,
            cmd_cancel_task,
            cmd_write_text_file,
            cmd_cli_install_status,
            cmd_install_cli,
            cmd_uninstall_cli,
            cmd_platform_status,
            cmd_platform_login,
            cmd_platform_logout,
            cmd_platform_list_templates,
            cmd_platform_template_to_schema,
            cmd_platform_list_upload_targets,
            cmd_platform_upload_chunked,
            cmd_platform_download_errors,
            cmd_list_task_history,
            cmd_append_task_history,
            cmd_clear_task_history,
            cmd_sync_active_tasks,
            cmd_take_interrupted_tasks,
            cmd_take_initial_deep_link,
            cmd_take_initial_file,
            cmd_reveal_in_folder,
            cmd_set_window_theme,
            ops_commands::cmd_align_delimited,
            ops_commands::cmd_fixed_width_check_align,
            ops_commands::cmd_fixed_convert,
            ops_commands::cmd_split_by_column,
            ops_commands::cmd_log_analyze,
            ops_commands::cmd_log_slice_time,
            ops_commands::cmd_log_extract_trace,
            ops_commands::cmd_rename_preview,
            ops_commands::cmd_rename_execute,
            ops_commands::cmd_rename_undo,
            ops_commands::cmd_rename_last_journal,
            ops_commands::cmd_json_to_csv,
            ops_commands::cmd_csv_to_json,
            ops_commands::cmd_bin_fixed_convert,
            ops_commands::cmd_preview_hex,
            app_log::cmd_log_frontend_event,
            app_log::cmd_get_diagnostic_summary,
            app_log::cmd_check_app_update,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run OttoK");
}
