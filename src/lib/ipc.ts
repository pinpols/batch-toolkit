import { Channel, invoke } from '@tauri-apps/api/core'
export { Channel, invoke }
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open, save } from '@tauri-apps/plugin-dialog'

import type {
  ChkGenerateOptions,
  ChkManifest,
  ChkVerifyResult,
  CleanFileReport,
  CliInstallResult,
  CliInstallStatus,
  DeepLinkPayload,
  DirectoryChkVerifyReport,
  DirectoryInspectReport,
  EncodingDetectResult,
  FileInspectOptions,
  FileInspectReport,
  FilePreview,
  FileProfileReport,
  FileSearchOptions,
  FileSearchReport,
  FileSniffResult,
  GzipInspectOptions,
  GzipInspectReport,
  GzipTransformReport,
  InterruptedTask,
  JsonlInspectReport,
  MaskOptions,
  MaskReport,
  MergeOptions,
  MergeReport,
  MockGenerateOptions,
  MockGenerateReport,
  NormalizeOptions,
  NormalizeReport,
  OttokRecipe,
  OttokSchemaContract,
  PlatformChannelSummary,
  PlatformErrorDownloadReport,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
  PlatformUploadReport,
  PlatformUploadRequest,
  PlatformUploadTarget,
  ProfileOptions,
  RecipeRunReport,
  ReconcileOptions,
  ReconcileReport,
  RulesValidateOptions,
  RulesValidateReport,
  SchemaValidateReport,
  SplitOptions,
  SplitReport,
  TaskHistoryRecord,
  TaskProgress,
  TranscodeOptions,
  TranscodeReport,
} from '@/types/toolkit'

export type ProgressHandler = (progress: TaskProgress) => void

function makeProgressChannel(onProgress?: ProgressHandler): Channel<TaskProgress> {
  const channel = new Channel<TaskProgress>()
  if (onProgress) {
    channel.onmessage = onProgress
  }
  return channel
}

export function createTaskId(prefix: string): string {
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
}

export async function pickLocalFile(): Promise<string | null> {
  const selected = await open({ multiple: false, directory: false })
  return typeof selected === 'string' ? selected : null
}

export async function pickMultipleFiles(): Promise<string[]> {
  const selected = await open({ multiple: true, directory: false })
  if (Array.isArray(selected)) return selected
  return typeof selected === 'string' ? [selected] : []
}

export async function pickLocalDirectory(): Promise<string | null> {
  const selected = await open({ multiple: false, directory: true })
  return typeof selected === 'string' ? selected : null
}

export async function pickSavePath(defaultPath?: string): Promise<string | null> {
  const selected = await save({ defaultPath })
  return typeof selected === 'string' ? selected : null
}

export async function listenFileDrop(
  onDrop: (paths: string[]) => void,
  onHover?: (hovering: boolean) => void,
): Promise<() => void> {
  try {
    const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === 'enter' || event.payload.type === 'over') {
        onHover?.(true)
      } else if (event.payload.type === 'leave') {
        onHover?.(false)
      } else if (event.payload.type === 'drop') {
        onHover?.(false)
        if (event.payload.paths.length > 0) {
          onDrop(event.payload.paths)
        }
      }
    })
    return unlisten
  } catch {
    // 非 Tauri 浏览器环境（如 vitest / vite 独立预览）安全降级为空监听
    return () => {}
  }
}

export async function cancelTask(taskId: string): Promise<boolean> {
  return invoke<boolean>('cmd_cancel_task', { taskId })
}

export async function sniffFile(path: string): Promise<FileSniffResult> {
  return invoke<FileSniffResult>('cmd_sniff_file', { path })
}

export async function inspectFile(
  taskId: string,
  path: string,
  options: FileInspectOptions,
  onProgress?: ProgressHandler,
): Promise<FileInspectReport> {
  return invoke<FileInspectReport>('cmd_inspect_file', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function validateRules(
  taskId: string,
  path: string,
  options: RulesValidateOptions,
  onProgress?: ProgressHandler,
): Promise<RulesValidateReport> {
  return invoke<RulesValidateReport>('cmd_validate_rules', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function generateChk(
  taskId: string,
  path: string,
  options: ChkGenerateOptions = {},
  onProgress?: ProgressHandler,
): Promise<[string, ChkManifest]> {
  return invoke<[string, ChkManifest]>('cmd_generate_chk', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function verifyChk(
  taskId: string,
  path: string,
  chkPath: string | null = null,
  onProgress?: ProgressHandler,
): Promise<ChkVerifyResult> {
  return invoke<ChkVerifyResult>('cmd_verify_chk', {
    taskId,
    path,
    chkPath,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function verifyDirectoryChk(
  taskId: string,
  dir: string,
): Promise<DirectoryChkVerifyReport> {
  return invoke<DirectoryChkVerifyReport>('cmd_verify_directory_chk', { taskId, dir })
}

export async function previewLines(path: string, startLine = 1, limit = 50): Promise<FilePreview> {
  return invoke<FilePreview>('cmd_preview_lines', { path, startLine, limit })
}

export async function previewTail(path: string, limit = 50): Promise<FilePreview> {
  return invoke<FilePreview>('cmd_preview_tail', { path, limit })
}

export async function searchFile(
  taskId: string,
  path: string,
  options: FileSearchOptions,
  onProgress?: ProgressHandler,
): Promise<FileSearchReport> {
  return invoke<FileSearchReport>('cmd_search_file', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function cleanFile(
  taskId: string,
  path: string,
  cleanPath: string,
  badPath: string,
  options: FileInspectOptions,
  onProgress?: ProgressHandler,
): Promise<CleanFileReport> {
  return invoke<CleanFileReport>('cmd_clean_file', {
    taskId,
    path,
    cleanPath,
    badPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function normalizeFile(
  taskId: string,
  path: string,
  options: NormalizeOptions,
  onProgress?: ProgressHandler,
): Promise<NormalizeReport> {
  return invoke<NormalizeReport>('cmd_normalize_file', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function splitFile(
  taskId: string,
  path: string,
  options: SplitOptions,
  onProgress?: ProgressHandler,
): Promise<SplitReport> {
  return invoke<SplitReport>('cmd_split_file', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function mergeFiles(
  taskId: string,
  options: MergeOptions,
  onProgress?: ProgressHandler,
): Promise<MergeReport> {
  return invoke<MergeReport>('cmd_merge_files', {
    taskId,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function reconcileFiles(
  taskId: string,
  leftPath: string,
  rightPath: string,
  options: ReconcileOptions,
  onProgress?: ProgressHandler,
): Promise<ReconcileReport> {
  return invoke<ReconcileReport>('cmd_reconcile_files', {
    taskId,
    leftPath,
    rightPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function maskFile(
  taskId: string,
  path: string,
  options: MaskOptions,
  onProgress?: ProgressHandler,
): Promise<MaskReport> {
  return invoke<MaskReport>('cmd_mask_file', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function generateMockFile(
  taskId: string,
  options: MockGenerateOptions,
  onProgress?: ProgressHandler,
): Promise<MockGenerateReport> {
  return invoke<MockGenerateReport>('cmd_generate_mock', {
    taskId,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function detectEncoding(path: string): Promise<EncodingDetectResult> {
  return invoke<EncodingDetectResult>('cmd_detect_encoding', { path })
}

export async function transcodeFile(
  taskId: string,
  path: string,
  options: TranscodeOptions,
  onProgress?: ProgressHandler,
): Promise<TranscodeReport> {
  return invoke<TranscodeReport>('cmd_transcode_file', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function inspectGzip(
  taskId: string,
  path: string,
  options: GzipInspectOptions,
  onProgress?: ProgressHandler,
): Promise<GzipInspectReport> {
  return invoke<GzipInspectReport>('cmd_inspect_gzip', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function compressGzip(
  taskId: string,
  path: string,
  outputPath: string,
  generateChkFlag: boolean,
  onProgress?: ProgressHandler,
): Promise<GzipTransformReport> {
  return invoke<GzipTransformReport>('cmd_compress_gzip', {
    taskId,
    path,
    outputPath,
    generateChk: generateChkFlag,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function decompressGzip(
  taskId: string,
  path: string,
  outputPath: string,
  generateChkFlag: boolean,
  onProgress?: ProgressHandler,
): Promise<GzipTransformReport> {
  return invoke<GzipTransformReport>('cmd_decompress_gzip', {
    taskId,
    path,
    outputPath,
    generateChk: generateChkFlag,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function inspectJsonl(
  taskId: string,
  path: string,
  maxIssues = 50,
  onProgress?: ProgressHandler,
): Promise<JsonlInspectReport> {
  return invoke<JsonlInspectReport>('cmd_inspect_jsonl', {
    taskId,
    path,
    maxIssues,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function inferSchema(
  path: string,
  delimiter = ',',
  csvQuoted = true,
): Promise<OttokSchemaContract> {
  return invoke<OttokSchemaContract>('cmd_infer_schema', { path, delimiter, csvQuoted })
}

export async function validateSchema(
  taskId: string,
  path: string,
  contract: OttokSchemaContract,
  onProgress?: ProgressHandler,
): Promise<SchemaValidateReport> {
  return invoke<SchemaValidateReport>('cmd_validate_schema', {
    taskId,
    path,
    contract,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function profileFile(
  taskId: string,
  path: string,
  options: ProfileOptions,
  onProgress?: ProgressHandler,
): Promise<FileProfileReport> {
  return invoke<FileProfileReport>('cmd_profile_file', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function inspectDirectory(
  taskId: string,
  dir: string,
  onProgress?: ProgressHandler,
): Promise<DirectoryInspectReport> {
  return invoke<DirectoryInspectReport>('cmd_inspect_directory', {
    taskId,
    dir,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function runRecipe(
  taskId: string,
  path: string,
  outputDir: string,
  recipe: OttokRecipe,
  onProgress?: ProgressHandler,
): Promise<RecipeRunReport> {
  return invoke<RecipeRunReport>('cmd_run_recipe', {
    taskId,
    path,
    outputDir,
    recipe,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function readTextFile(path: string): Promise<string> {
  return invoke<string>('cmd_read_text_file', { path })
}

export async function writeTextFile(path: string, content: string): Promise<void> {
  return invoke<void>('cmd_write_text_file', { path, content })
}

export async function getCliInstallStatus(): Promise<CliInstallStatus> {
  return invoke<CliInstallStatus>('cmd_cli_install_status')
}

export async function installCli(): Promise<CliInstallResult> {
  return invoke<CliInstallResult>('cmd_install_cli')
}

export async function uninstallCli(): Promise<CliInstallResult> {
  return invoke<CliInstallResult>('cmd_uninstall_cli')
}

export async function takeInitialDeepLink(): Promise<DeepLinkPayload | null> {
  try {
    return await invoke<DeepLinkPayload | null>('cmd_take_initial_deep_link')
  } catch {
    return null
  }
}

export async function takeInitialLaunchFile(): Promise<string | null> {
  try {
    return await invoke<string | null>('cmd_take_initial_file')
  } catch {
    return null
  }
}

export async function revealInFolder(path: string): Promise<void> {
  return invoke<void>('cmd_reveal_in_folder', { path })
}

export async function listTaskHistory(limit = 100): Promise<TaskHistoryRecord[]> {
  try {
    return await invoke<TaskHistoryRecord[]>('cmd_list_task_history', { limit })
  } catch {
    return []
  }
}

export async function appendTaskHistory(record: TaskHistoryRecord): Promise<void> {
  try {
    await invoke<void>('cmd_append_task_history', { record })
  } catch {
    // 非 Tauri 环境安全忽略
  }
}

export async function clearTaskHistory(): Promise<void> {
  await invoke<void>('cmd_clear_task_history')
}

export async function syncActiveTasks(tasks: InterruptedTask[]): Promise<void> {
  try {
    await invoke<void>('cmd_sync_active_tasks', { tasks })
  } catch {
    // 非 Tauri 环境安全忽略
  }
}

export async function takeInterruptedTasks(): Promise<InterruptedTask[]> {
  try {
    return await invoke<InterruptedTask[]>('cmd_take_interrupted_tasks')
  } catch {
    return []
  }
}

export async function getPlatformStatus(): Promise<PlatformSessionStatus> {
  try {
    return await invoke<PlatformSessionStatus>('cmd_platform_status')
  } catch {
    return { connected: false, baseUrl: null, username: null, tenantId: null, authorities: [] }
  }
}

export async function platformLogin(
  baseUrl: string,
  username: string,
  password: string,
): Promise<PlatformSessionStatus> {
  return invoke<PlatformSessionStatus>('cmd_platform_login', { baseUrl, username, password })
}

export async function platformLogout(): Promise<PlatformSessionStatus> {
  return invoke<PlatformSessionStatus>('cmd_platform_logout')
}

export async function platformListTemplates(): Promise<PlatformFileTemplateSummary[]> {
  return invoke<PlatformFileTemplateSummary[]>('cmd_platform_list_templates')
}

export async function platformTemplateToSchema(
  template: PlatformFileTemplateSummary,
): Promise<OttokSchemaContract> {
  return invoke<OttokSchemaContract>('cmd_platform_template_to_schema', { template })
}

export async function platformListUploadTargets(): Promise<
  [PlatformUploadTarget[], PlatformChannelSummary[]]
> {
  return invoke<[PlatformUploadTarget[], PlatformChannelSummary[]]>(
    'cmd_platform_list_upload_targets',
  )
}

export async function platformUploadChunked(
  taskId: string,
  request: PlatformUploadRequest,
  onProgress?: ProgressHandler,
): Promise<PlatformUploadReport> {
  return invoke<PlatformUploadReport>('cmd_platform_upload_chunked', {
    taskId,
    request,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function platformDownloadErrors(
  fileId: number,
  savePath: string,
): Promise<PlatformErrorDownloadReport> {
  return invoke<PlatformErrorDownloadReport>('cmd_platform_download_errors', { fileId, savePath })
}

export async function syncWindowTheme(mode: 'system' | 'light' | 'dark'): Promise<void> {
  try {
    await invoke<void>('cmd_set_window_theme', { mode })
  } catch {
    // 非 Tauri 浏览器或测试环境安全忽略原生窗口主题同步
  }
}
