import { Channel, invoke } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open, save } from '@tauri-apps/plugin-dialog'

import type {
  ChkGenerateOptions,
  ChkManifest,
  ChkVerifyResult,
  CleanFileReport,
  DirectoryChkVerifyReport,
  FileInspectOptions,
  FileInspectReport,
  FilePreview,
  FileSearchOptions,
  FileSearchReport,
  FileSniffResult,
  MaskOptions,
  MaskReport,
  MergeOptions,
  MergeReport,
  MockGenerateOptions,
  MockGenerateReport,
  NormalizeOptions,
  NormalizeReport,
  ReconcileOptions,
  ReconcileReport,
  RulesValidateOptions,
  RulesValidateReport,
  SplitOptions,
  SplitReport,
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

export async function writeTextFile(path: string, content: string): Promise<void> {
  return invoke<void>('cmd_write_text_file', { path, content })
}

export async function syncWindowTheme(mode: 'system' | 'light' | 'dark'): Promise<void> {
  try {
    await invoke<void>('cmd_set_window_theme', { mode })
  } catch {
    // 非 Tauri 浏览器或测试环境安全忽略原生窗口主题同步
  }
}
