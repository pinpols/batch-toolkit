import { Channel, invoke } from '@/lib/ipc'

import type {
  BatchRenameExecuteReport,
  BatchRenameOptions,
  BatchRenamePreviewReport,
  ColumnSplitOptions,
  ColumnSplitReport,
  DelimitedAlignOptions,
  DelimitedAlignReport,
  FixedConvertOptions,
  FixedConvertReport,
  FixedWidthOptions,
  FixedWidthReport,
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
