use std::path::PathBuf;

use batch_toolkit_core::{
    generate_chk_file, inspect_file, preview_lines, verify_chk_file, ChkManifest, ChkVerifyResult,
    FileInspectOptions, FileInspectReport, FilePreview,
};

#[tauri::command]
fn cmd_inspect_file(
    path: String,
    options: FileInspectOptions,
) -> Result<FileInspectReport, String> {
    inspect_file(&PathBuf::from(path), &options).map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_generate_chk(path: String) -> Result<(String, ChkManifest), String> {
    generate_chk_file(&PathBuf::from(path), None)
        .map(|(p, m)| (p.display().to_string(), m))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_verify_chk(path: String, chk_path: Option<String>) -> Result<ChkVerifyResult, String> {
    let chk = chk_path.map(PathBuf::from);
    verify_chk_file(&PathBuf::from(path), chk.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_preview_lines(path: String, start_line: u64, limit: usize) -> Result<FilePreview, String> {
    preview_lines(&PathBuf::from(path), start_line, limit).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            cmd_inspect_file,
            cmd_generate_chk,
            cmd_verify_chk,
            cmd_preview_lines,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Batch Toolkit");
}
