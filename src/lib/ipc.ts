import { Channel, invoke } from '@tauri-apps/api/core'
export * from '@/lib/ipcFileOps'
export * from '@/lib/ipcPlatform'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open, save } from '@tauri-apps/plugin-dialog'

import { isTauriRuntime } from '@/lib/runtime'

import type {
  ChkGenerateOptions,
  ChkManifest,
  ChkVerifyResult,
  CliInstallResult,
  CliInstallStatus,
  DeepLinkPayload,
  DirectoryChkVerifyReport,
  DirectoryInspectReport,
  FileInspectOptions,
  FileInspectReport,
  FilePreview,
  FileProfileReport,
  FileSearchOptions,
  FileSearchReport,
  FileSniffResult,
  GzipInspectOptions,
  GzipInspectReport,
  InterruptedTask,
  JsonlInspectReport,
  MaskOptions,
  MaskReport,
  OttokRecipe,
  OttokSchemaContract,
  PlatformSessionStatus,
  ProfileOptions,
  RecipeRunReport,
  RulesValidateOptions,
  RulesValidateReport,
  SchemaValidateReport,
  TaskHistoryRecord,
  TaskProgress,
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
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockPickLocalFile()
  const selected = await open({ multiple: false, directory: false })
  return typeof selected === 'string' ? selected : null
}

export async function pickMultipleFiles(): Promise<string[]> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM3')).mockPickMultipleFiles()
  const selected = await open({ multiple: true, directory: false })
  if (Array.isArray(selected)) return selected
  return typeof selected === 'string' ? [selected] : []
}

export async function pickLocalDirectory(): Promise<string | null> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM2')).mockPickLocalDirectory()
  const selected = await open({ multiple: false, directory: true })
  return typeof selected === 'string' ? selected : null
}

export async function pickSavePath(defaultPath?: string): Promise<string | null> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM2')).mockPickSavePath(defaultPath)
  const selected = await save({ defaultPath })
  return typeof selected === 'string' ? selected : null
}

export async function listenFileDrop(
  onDrop: (paths: string[]) => void,
  onHover?: (hovering: boolean) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {}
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
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockCancelTask(taskId)
  return invoke<boolean>('cmd_cancel_task', { taskId })
}

export async function sniffFile(path: string): Promise<FileSniffResult> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockSniffFile(path)
  return invoke<FileSniffResult>('cmd_sniff_file', { path })
}

export async function inspectFile(
  taskId: string,
  path: string,
  options: FileInspectOptions,
  onProgress?: ProgressHandler,
): Promise<FileInspectReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockIpc')).mockInspectFile(taskId, path, onProgress)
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockValidateRules(taskId, path, options, onProgress)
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockGenerateChk(taskId, path, options, onProgress)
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockVerifyChk(taskId, path, chkPath, onProgress)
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
  if (!isTauriRuntime()) return (await import('@/lib/mockM2')).mockVerifyDirectoryChk(taskId, dir)
  return invoke<DirectoryChkVerifyReport>('cmd_verify_directory_chk', { taskId, dir })
}

export async function previewLines(path: string, startLine = 1, limit = 50): Promise<FilePreview> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockPreviewLines(path, startLine, limit)
  return invoke<FilePreview>('cmd_preview_lines', { path, startLine, limit })
}

export async function previewTail(path: string, limit = 50): Promise<FilePreview> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM2')).mockPreviewTail(path, limit)
  return invoke<FilePreview>('cmd_preview_tail', { path, limit })
}

export async function searchFile(
  taskId: string,
  path: string,
  options: FileSearchOptions,
  onProgress?: ProgressHandler,
): Promise<FileSearchReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockSearchFile(taskId, path, options, onProgress)
  return invoke<FileSearchReport>('cmd_search_file', {
    taskId,
    path,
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockIpc')).mockMaskFile(taskId, path, options, onProgress)
  return invoke<MaskReport>('cmd_mask_file', {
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockInspectGzip(taskId, path, options, onProgress)
  return invoke<GzipInspectReport>('cmd_inspect_gzip', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function inspectJsonl(
  taskId: string,
  path: string,
  maxIssues = 50,
  onProgress?: ProgressHandler,
): Promise<JsonlInspectReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockInspectJsonl(taskId, path, maxIssues, onProgress)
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockInferSchema(path, delimiter, csvQuoted)
  return invoke<OttokSchemaContract>('cmd_infer_schema', { path, delimiter, csvQuoted })
}

export async function validateSchema(
  taskId: string,
  path: string,
  contract: OttokSchemaContract,
  onProgress?: ProgressHandler,
): Promise<SchemaValidateReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockValidateSchema(taskId, path, contract, onProgress)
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockProfileFile(taskId, path, options, onProgress)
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM2')).mockInspectDirectory(taskId, dir, onProgress)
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM4')).mockRunRecipe(taskId, path, outputDir, recipe, onProgress)
  }
  return invoke<RecipeRunReport>('cmd_run_recipe', {
    taskId,
    path,
    outputDir,
    recipe,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function readTextFile(path: string): Promise<string> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM2')).mockReadTextFile(path)
  return invoke<string>('cmd_read_text_file', { path })
}

export async function writeTextFile(path: string, content: string): Promise<void> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM2')).mockWriteTextFile(path, content)
  return invoke<void>('cmd_write_text_file', { path, content })
}

export async function getCliInstallStatus(): Promise<CliInstallStatus> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockGetCliInstallStatus()
  return invoke<CliInstallStatus>('cmd_cli_install_status')
}

export async function installCli(): Promise<CliInstallResult> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockInstallCli()
  return invoke<CliInstallResult>('cmd_install_cli')
}

export async function uninstallCli(): Promise<CliInstallResult> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockUninstallCli()
  return invoke<CliInstallResult>('cmd_uninstall_cli')
}

export async function takeInitialDeepLink(): Promise<DeepLinkPayload | null> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockTakeInitialDeepLink()
  try {
    return await invoke<DeepLinkPayload | null>('cmd_take_initial_deep_link')
  } catch {
    return null
  }
}

export async function takeInitialLaunchFile(): Promise<string | null> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockTakeInitialLaunchFile()
  try {
    return await invoke<string | null>('cmd_take_initial_file')
  } catch {
    return null
  }
}

export async function revealInFolder(path: string): Promise<void> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockRevealInFolder(path)
  return invoke<void>('cmd_reveal_in_folder', { path })
}

export async function listTaskHistory(limit = 100): Promise<TaskHistoryRecord[]> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockListTaskHistory(limit)
  try {
    return await invoke<TaskHistoryRecord[]>('cmd_list_task_history', { limit })
  } catch {
    return []
  }
}

export async function appendTaskHistory(record: TaskHistoryRecord): Promise<void> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockAppendTaskHistory(record)
  try {
    await invoke<void>('cmd_append_task_history', { record })
  } catch {
    // 非 Tauri 环境安全忽略
  }
}

export async function clearTaskHistory(): Promise<void> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockClearTaskHistory()
  await invoke<void>('cmd_clear_task_history')
}

export async function syncActiveTasks(tasks: InterruptedTask[]): Promise<void> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockSyncActiveTasks(tasks)
  try {
    await invoke<void>('cmd_sync_active_tasks', { tasks })
  } catch {
    // 非 Tauri 环境安全忽略
  }
}

export async function takeInterruptedTasks(): Promise<InterruptedTask[]> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockTakeInterruptedTasks()
  try {
    return await invoke<InterruptedTask[]>('cmd_take_interrupted_tasks')
  } catch {
    return []
  }
}

export async function getPlatformStatus(): Promise<PlatformSessionStatus> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockGetPlatformStatus()
  try {
    return await invoke<PlatformSessionStatus>('cmd_platform_status')
  } catch {
    return { connected: false, baseUrl: null, username: null, tenantId: null, authorities: [] }
  }
}

export async function syncWindowTheme(mode: 'system' | 'light' | 'dark'): Promise<void> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockSyncWindowTheme(mode)
  try {
    await invoke<void>('cmd_set_window_theme', { mode })
  } catch {
    // 非 Tauri 浏览器或测试环境安全忽略原生窗口主题同步
  }
}
