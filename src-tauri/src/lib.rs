mod app_log;
mod cli_installer;
mod core_commands;
mod deep_link;
mod history;
mod macos_menu;
mod ops_commands;
mod platform_client;
mod task_guard;

use std::path::PathBuf;
use std::sync::Mutex;

use batch_toolkit_core::{OttokSchemaContract, TaskProgress};
use core_commands::*;
use deep_link::{parse_ottok_deep_link, DeepLinkPayload, InitialDeepLink};
use history::{InterruptedTask, LocalHistoryStore, TaskHistoryRecord};
use platform_client::{
    convert_template_to_schema, PlatformChannelSummary, PlatformClientState,
    PlatformErrorDownloadReport, PlatformFileTemplatePage, PlatformFileTemplateSummary,
    PlatformLoginResult, PlatformSessionStatus, PlatformTenantSummary, PlatformUploadReport,
    PlatformUploadRequest, PlatformUploadTarget,
};
use task_guard::TaskRegistry;
use tauri::ipc::Channel;
use tauri::{Emitter, Manager, State};
use tauri_plugin_deep_link::DeepLinkExt;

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
) -> Result<PlatformLoginResult, String> {
    let client = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || client.login(&base_url, &username, &password))
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_platform_verify_mfa(
    challenge_id: String,
    code: String,
    trust_device: bool,
    state: State<'_, PlatformClientState>,
) -> Result<PlatformLoginResult, String> {
    let client = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        client.verify_mfa(&challenge_id, &code, trust_device)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
fn cmd_platform_cancel_mfa(state: State<'_, PlatformClientState>) {
    state.cancel_mfa();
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
async fn cmd_platform_load_saved_password(
    base_url: String,
    username: String,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        platform_client::credentials::load_password(&base_url, &username)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_platform_save_password(
    base_url: String,
    username: String,
    password: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        platform_client::credentials::save_password(&base_url, &username, &password)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_platform_delete_saved_password(
    base_url: String,
    username: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _ = platform_client::credentials::delete_trusted_device(&base_url, &username);
        platform_client::credentials::delete_password(&base_url, &username)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
async fn cmd_platform_list_tenants(
    state: State<'_, PlatformClientState>,
) -> Result<Vec<PlatformTenantSummary>, String> {
    let client = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || client.list_tenants())
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
fn cmd_platform_switch_tenant(
    tenant_id: String,
    state: State<'_, PlatformClientState>,
) -> Result<PlatformSessionStatus, String> {
    state.switch_tenant(&tenant_id)
}

#[tauri::command]
async fn cmd_platform_list_templates(
    keyword: Option<String>,
    page_no: Option<u32>,
    page_size: Option<u32>,
    state: State<'_, PlatformClientState>,
) -> Result<PlatformFileTemplatePage, String> {
    let client = state.inner().clone();
    let page = page_no.unwrap_or(1);
    let size = page_size.unwrap_or(15);
    tauri::async_runtime::spawn_blocking(move || {
        client.list_file_templates(keyword.as_deref(), page, size)
    })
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
        let status = if target.is_dir() {
            std::process::Command::new("open").arg(&target).status()
        } else {
            std::process::Command::new("open")
                .arg("-R")
                .arg(&target)
                .status()
        };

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
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            macos_menu::install_macos_menu(app)?;
            if let Ok(Some(urls)) = app.deep_link().get_current() {
                if let Some(payload) = urls
                    .into_iter()
                    .find_map(|url| parse_ottok_deep_link(url.as_str()))
                {
                    app.state::<InitialDeepLink>().set(payload);
                }
            }
            let app_handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                if let Some(payload) = event
                    .urls()
                    .into_iter()
                    .find_map(|url| parse_ottok_deep_link(url.as_str()))
                {
                    app_handle.state::<InitialDeepLink>().set(payload.clone());
                    if let Some(window) = app_handle.get_webview_window("main") {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                    let _ = app_handle.emit("ottok://deep-link", payload);
                }
            });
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
            cmd_platform_verify_mfa,
            cmd_platform_cancel_mfa,
            cmd_platform_logout,
            cmd_platform_load_saved_password,
            cmd_platform_save_password,
            cmd_platform_delete_saved_password,
            cmd_platform_list_tenants,
            cmd_platform_switch_tenant,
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
            ops_commands::cmd_mcp_host_statuses,
            ops_commands::cmd_mcp_setup_preview,
            ops_commands::cmd_mcp_setup_apply,
            ops_commands::cmd_mcp_setup_uninstall,
            ops_commands::cmd_mcp_doctor,
            app_log::cmd_log_frontend_event,
            app_log::cmd_get_diagnostic_summary,
            app_log::cmd_check_app_update,
            app_log::cmd_cleanup_local_data,
            app_log::cmd_open_local_data_dir,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run OttoK");
}
