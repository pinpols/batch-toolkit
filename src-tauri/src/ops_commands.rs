//! v0.3 薄适配层命令：分隔符/定长对齐与互转、按列分组拆分、运维大日志分析/切片/抽丝、批量重命名。

use std::fs;
use std::path::{Path, PathBuf};

use batch_toolkit_core::{
    BatchRenameExecuteReport, BatchRenameOptions, BatchRenamePreviewReport, BinFixedConvertOptions,
    BinFixedConvertReport, ColumnSplitOptions, ColumnSplitReport, CsvToJsonOptions,
    CsvToJsonReport, DEFAULT_DOCTOR_TIMEOUT_MS, DataAccessLevel, DelimitedAlignOptions,
    DelimitedAlignReport, FixedConvertOptions, FixedConvertReport, FixedWidthOptions,
    FixedWidthReport, HexDumpReport, JsonToCsvOptions, JsonToCsvReport, LogAnalyzeOptions,
    LogAnalyzeReport, LogTimeSliceOptions, LogTimeSliceReport, LogTraceExtractOptions,
    LogTraceExtractReport, McpApplyResult, McpConfigScope, McpDoctorReport, McpHost, McpHostStatus,
    McpSetupPreview, McpSetupRequest, RenameJournalEntry, TaskProgress,
    align_delimited_file_with_progress, analyze_log_with_progress, apply_mcp_setup,
    check_or_align_fixed_width_with_progress, convert_bin_fixed_with_progress,
    convert_fixed_delimited_with_progress, csv_to_json_with_progress, execute_batch_rename,
    extract_log_trace_with_progress, inspect_mcp_host_statuses, json_to_csv_with_progress,
    preview_batch_rename, preview_hex_dump, preview_mcp_setup, resolve_user_home_dir,
    run_mcp_doctor, slice_log_by_time_with_progress, split_by_column_with_progress,
    undo_batch_rename, uninstall_mcp_setup,
};
use tauri::State;
use tauri::ipc::Channel;

use crate::cli_installer::resolve_mcp_binary;
use crate::history::LocalHistoryStore;
use crate::task_guard::TaskRegistry;

fn normalized_path_key(raw: &str) -> String {
    let p = Path::new(raw);
    let resolved = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        resolved.to_string_lossy().to_lowercase()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        resolved.to_string_lossy().into_owned()
    }
}

/// 防止误将输出路径指向原文件导致原地覆盖丢失原始数据。
pub fn reject_same_source_and_output(source: &str, output: &str) -> Result<(), String> {
    if !source.trim().is_empty()
        && !output.trim().is_empty()
        && normalized_path_key(source) == normalized_path_key(output)
    {
        return Err("为防止误覆盖原文件，输出路径不能与源文件路径相同，请另存为新文件".to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn cmd_align_delimited(
    task_id: String,
    source_path: String,
    output_path: String,
    options: DelimitedAlignOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<DelimitedAlignReport, String> {
    reject_same_source_and_output(&source_path, &output_path)?;
    let target = output_path.clone();
    registry
        .run_guarded(&task_id, &[&target], move |cancel| {
            align_delimited_file_with_progress(
                &PathBuf::from(source_path),
                &PathBuf::from(output_path),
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
pub async fn cmd_fixed_width_check_align(
    task_id: String,
    source_path: String,
    output_path: Option<String>,
    options: FixedWidthOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<FixedWidthReport, String> {
    if let Some(ref out) = output_path {
        reject_same_source_and_output(&source_path, out)?;
    }
    let lock_paths: Vec<String> = output_path.iter().cloned().collect();
    let lock_refs: Vec<&str> = lock_paths.iter().map(String::as_str).collect();
    registry
        .run_guarded(&task_id, &lock_refs, move |cancel| {
            let out_buf = output_path.as_ref().map(PathBuf::from);
            check_or_align_fixed_width_with_progress(
                &PathBuf::from(source_path),
                out_buf.as_deref(),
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
pub async fn cmd_fixed_convert(
    task_id: String,
    source_path: String,
    output_path: String,
    options: FixedConvertOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<FixedConvertReport, String> {
    reject_same_source_and_output(&source_path, &output_path)?;
    let target = output_path.clone();
    registry
        .run_guarded(&task_id, &[&target], move |cancel| {
            convert_fixed_delimited_with_progress(
                &PathBuf::from(source_path),
                &PathBuf::from(output_path),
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
pub async fn cmd_split_by_column(
    task_id: String,
    source_path: String,
    output_dir: String,
    options: ColumnSplitOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<ColumnSplitReport, String> {
    let target = output_dir.clone();
    registry
        .run_guarded(&task_id, &[&target], move |cancel| {
            split_by_column_with_progress(
                &PathBuf::from(source_path),
                &PathBuf::from(output_dir),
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
pub async fn cmd_log_analyze(
    task_id: String,
    path: String,
    options: LogAnalyzeOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<LogAnalyzeReport, String> {
    registry
        .run_guarded(&task_id, &[], move |cancel| {
            analyze_log_with_progress(&PathBuf::from(path), &options, Some(cancel), |p| {
                let _ = on_progress.send(p);
            })
        })
        .await
}

#[tauri::command]
pub async fn cmd_log_slice_time(
    task_id: String,
    source_path: String,
    output_path: String,
    options: LogTimeSliceOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<LogTimeSliceReport, String> {
    reject_same_source_and_output(&source_path, &output_path)?;
    let target = output_path.clone();
    registry
        .run_guarded(&task_id, &[&target], move |cancel| {
            slice_log_by_time_with_progress(
                &PathBuf::from(source_path),
                &PathBuf::from(output_path),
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
pub async fn cmd_log_extract_trace(
    task_id: String,
    source_path: String,
    output_path: String,
    options: LogTraceExtractOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<LogTraceExtractReport, String> {
    reject_same_source_and_output(&source_path, &output_path)?;
    let target = output_path.clone();
    registry
        .run_guarded(&task_id, &[&target], move |cancel| {
            extract_log_trace_with_progress(
                &PathBuf::from(source_path),
                &PathBuf::from(output_path),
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
pub async fn cmd_rename_preview(
    dir: String,
    options: BatchRenameOptions,
) -> Result<BatchRenamePreviewReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        preview_batch_rename(&PathBuf::from(dir), &options)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_rename_execute(
    dir: String,
    options: BatchRenameOptions,
    history: State<'_, LocalHistoryStore>,
) -> Result<BatchRenameExecuteReport, String> {
    let report = tauri::async_runtime::spawn_blocking(move || {
        execute_batch_rename(&PathBuf::from(dir), &options)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
    .map_err(|e| e.to_string())?;
    if !report.journal.is_empty() {
        let _ = history.save_rename_journal(&report.journal);
    }
    Ok(report)
}

#[tauri::command]
pub async fn cmd_rename_undo(
    journal: Vec<RenameJournalEntry>,
    history: State<'_, LocalHistoryStore>,
) -> Result<BatchRenameExecuteReport, String> {
    let report = tauri::async_runtime::spawn_blocking(move || undo_batch_rename(&journal))
        .await
        .map_err(|e| format!("任务执行异常: {e}"))?
        .map_err(|e| e.to_string())?;
    let _ = history.clear_rename_journal();
    Ok(report)
}

#[tauri::command]
pub fn cmd_rename_last_journal(
    history: State<'_, LocalHistoryStore>,
) -> Result<Vec<RenameJournalEntry>, String> {
    history.load_rename_journal()
}

#[tauri::command]
pub async fn cmd_json_to_csv(
    task_id: String,
    source_path: String,
    output_path: String,
    options: JsonToCsvOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<JsonToCsvReport, String> {
    reject_same_source_and_output(&source_path, &output_path)?;
    let target = output_path.clone();
    registry
        .run_guarded(&task_id, &[&target], move |cancel| {
            json_to_csv_with_progress(
                &PathBuf::from(source_path),
                &PathBuf::from(output_path),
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
pub async fn cmd_csv_to_json(
    task_id: String,
    source_path: String,
    output_path: String,
    options: CsvToJsonOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<CsvToJsonReport, String> {
    reject_same_source_and_output(&source_path, &output_path)?;
    let target = output_path.clone();
    registry
        .run_guarded(&task_id, &[&target], move |cancel| {
            csv_to_json_with_progress(
                &PathBuf::from(source_path),
                &PathBuf::from(output_path),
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
pub async fn cmd_bin_fixed_convert(
    task_id: String,
    source_path: String,
    output_path: String,
    options: BinFixedConvertOptions,
    on_progress: Channel<TaskProgress>,
    registry: State<'_, TaskRegistry>,
) -> Result<BinFixedConvertReport, String> {
    reject_same_source_and_output(&source_path, &output_path)?;
    let target = output_path.clone();
    registry
        .run_guarded(&task_id, &[&target], move |cancel| {
            convert_bin_fixed_with_progress(
                &PathBuf::from(source_path),
                &PathBuf::from(output_path),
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
pub async fn cmd_preview_hex(
    path: String,
    start_offset: u64,
    max_bytes: usize,
) -> Result<HexDumpReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        preview_hex_dump(&PathBuf::from(path), start_offset, max_bytes)
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
    .map_err(|e| e.to_string())
}

fn clean_opt_path(raw: Option<String>) -> Option<PathBuf> {
    raw.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

#[tauri::command]
pub async fn cmd_mcp_host_statuses(
    project_dir: Option<String>,
) -> Result<Vec<McpHostStatus>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home_dir = resolve_user_home_dir().map_err(|e| e.to_string())?;
        let project = clean_opt_path(project_dir);
        Ok(inspect_mcp_host_statuses(
            &home_dir,
            project.as_deref(),
            None,
        ))
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
pub async fn cmd_mcp_setup_preview(request: McpSetupRequest) -> Result<McpSetupPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home_dir = resolve_user_home_dir().map_err(|e| e.to_string())?;
        let ottok_bin = resolve_mcp_binary();
        preview_mcp_setup(&request, &ottok_bin, &home_dir).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
pub async fn cmd_mcp_setup_apply(request: McpSetupRequest) -> Result<McpApplyResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home_dir = resolve_user_home_dir().map_err(|e| e.to_string())?;
        let ottok_bin = resolve_mcp_binary();
        apply_mcp_setup(&request, &ottok_bin, &home_dir).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
pub async fn cmd_mcp_setup_uninstall(
    host: McpHost,
    scope: McpConfigScope,
    project_dir: Option<String>,
) -> Result<McpApplyResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home_dir = resolve_user_home_dir().map_err(|e| e.to_string())?;
        let project = clean_opt_path(project_dir);
        uninstall_mcp_setup(host, scope, project.as_deref(), None, &home_dir)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[tauri::command]
pub async fn cmd_mcp_doctor(
    allow_dirs: Vec<String>,
    data_level: DataAccessLevel,
    project_dir: Option<String>,
) -> Result<McpDoctorReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home_dir = resolve_user_home_dir().map_err(|e| e.to_string())?;
        let ottok_bin = resolve_mcp_binary();
        let project = clean_opt_path(project_dir);
        Ok(run_mcp_doctor(
            &ottok_bin,
            &allow_dirs,
            data_level,
            &home_dir,
            project.as_deref(),
            DEFAULT_DOCTOR_TIMEOUT_MS,
        ))
    })
    .await
    .map_err(|e| format!("任务执行异常: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_identical_source_and_output_paths() {
        let dir = std::env::temp_dir().join("ottok_same_path_test");
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("sample.csv");
        let _ = fs::write(&file, "a,b\n1,2\n");
        let same = file.to_string_lossy().into_owned();
        let other = dir.join("sample.out.csv").to_string_lossy().into_owned();

        assert!(reject_same_source_and_output(&same, &same).is_err());
        assert!(reject_same_source_and_output(&same, &other).is_ok());

        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir(&dir);
    }
}
