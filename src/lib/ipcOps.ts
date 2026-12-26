import { listen } from '@tauri-apps/api/event'

import { Channel, invoke } from '@/lib/ipc'

import type {
  AppUpdateCheckResult,
  BatchRenameExecuteReport,
  BatchRenameOptions,
  BatchRenamePreviewReport,
  BinFixedConvertOptions,
  BinFixedConvertReport,
  ColumnSplitOptions,
  ColumnSplitReport,
  CsvToJsonOptions,
  CsvToJsonReport,
  DelimitedAlignOptions,
  DelimitedAlignReport,
  DiagnosticSummary,
  FixedConvertOptions,
  FixedConvertReport,
  FixedWidthOptions,
  FixedWidthReport,
  HexDumpReport,
  JsonToCsvOptions,
  JsonToCsvReport,
  LocalDataCleanupReport,
  LogAnalyzeOptions,
  LogAnalyzeReport,
  LogTimeSliceOptions,
  LogTimeSliceReport,
  LogTraceExtractOptions,
  LogTraceExtractReport,
  RenameJournalEntry,
} from '@/types/ops'
import type { TaskProgress } from '@/types/toolkit'

function makeProgressChannel(onProgress?: (p: TaskProgress) => void): Channel<TaskProgress> {
  const ch = new Channel<TaskProgress>()
  if (onProgress) {
    ch.onmessage = onProgress
  }
  return ch
}

export async function alignDelimitedFile(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: DelimitedAlignOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<DelimitedAlignReport> {
  return invoke<DelimitedAlignReport>('cmd_align_delimited', {
    taskId,
    sourcePath,
    outputPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function checkOrAlignFixedWidth(
  taskId: string,
  sourcePath: string,
  outputPath: string | null,
  options: FixedWidthOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<FixedWidthReport> {
  return invoke<FixedWidthReport>('cmd_fixed_width_check_align', {
    taskId,
    sourcePath,
    outputPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function convertFixedDelimited(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: FixedConvertOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<FixedConvertReport> {
  return invoke<FixedConvertReport>('cmd_fixed_convert', {
    taskId,
    sourcePath,
    outputPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function splitByColumn(
  taskId: string,
  sourcePath: string,
  outputDir: string,
  options: ColumnSplitOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<ColumnSplitReport> {
  return invoke<ColumnSplitReport>('cmd_split_by_column', {
    taskId,
    sourcePath,
    outputDir,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function analyzeLogFile(
  taskId: string,
  path: string,
  options: LogAnalyzeOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<LogAnalyzeReport> {
  return invoke<LogAnalyzeReport>('cmd_log_analyze', {
    taskId,
    path,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function sliceLogByTime(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: LogTimeSliceOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<LogTimeSliceReport> {
  return invoke<LogTimeSliceReport>('cmd_log_slice_time', {
    taskId,
    sourcePath,
    outputPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function extractLogTrace(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: LogTraceExtractOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<LogTraceExtractReport> {
  return invoke<LogTraceExtractReport>('cmd_log_extract_trace', {
    taskId,
    sourcePath,
    outputPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function previewBatchRename(
  dir: string,
  options: BatchRenameOptions,
): Promise<BatchRenamePreviewReport> {
  return invoke<BatchRenamePreviewReport>('cmd_rename_preview', { dir, options })
}

export async function executeBatchRename(
  dir: string,
  options: BatchRenameOptions,
): Promise<BatchRenameExecuteReport> {
  return invoke<BatchRenameExecuteReport>('cmd_rename_execute', { dir, options })
}

export async function undoBatchRename(
  journal: RenameJournalEntry[],
): Promise<BatchRenameExecuteReport> {
  return invoke<BatchRenameExecuteReport>('cmd_rename_undo', { journal })
}

export async function getLastRenameJournal(): Promise<RenameJournalEntry[]> {
  return invoke<RenameJournalEntry[]>('cmd_rename_last_journal')
}

export async function jsonToCsv(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: JsonToCsvOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<JsonToCsvReport> {
  return invoke<JsonToCsvReport>('cmd_json_to_csv', {
    taskId,
    sourcePath,
    outputPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function csvToJson(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: CsvToJsonOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<CsvToJsonReport> {
  return invoke<CsvToJsonReport>('cmd_csv_to_json', {
    taskId,
    sourcePath,
    outputPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function convertBinFixed(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: BinFixedConvertOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<BinFixedConvertReport> {
  return invoke<BinFixedConvertReport>('cmd_bin_fixed_convert', {
    taskId,
    sourcePath,
    outputPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function previewHexDump(
  path: string,
  startOffset = 0,
  maxBytes = 256,
): Promise<HexDumpReport> {
  return invoke<HexDumpReport>('cmd_preview_hex', { path, startOffset, maxBytes })
}

export async function logFrontendEvent(
  level: 'info' | 'warn' | 'error',
  scope: string,
  message: string,
): Promise<void> {
  try {
    await invoke<void>('cmd_log_frontend_event', { level, scope, message })
  } catch {
    // 非 Tauri 预览环境静默跳过
  }
}

export async function getDiagnosticSummary(): Promise<DiagnosticSummary> {
  return invoke<DiagnosticSummary>('cmd_get_diagnostic_summary')
}

export async function checkAppUpdate(endpoint?: string): Promise<AppUpdateCheckResult> {
  return invoke<AppUpdateCheckResult>('cmd_check_app_update', { endpoint: endpoint ?? null })
}

export async function cleanupLocalData(alsoUninstallCli: boolean): Promise<LocalDataCleanupReport> {
  return invoke<LocalDataCleanupReport>('cmd_cleanup_local_data', { alsoUninstallCli })
}

export async function openLocalDataDir(): Promise<string> {
  return invoke<string>('cmd_open_local_data_dir')
}

export async function listenMenuAction(handlers: Record<string, () => void>): Promise<() => void> {
  try {
    return await listen<string>('ottok://menu-action', (event) => handlers[event.payload]?.())
  } catch {
    return () => {}
  }
}
