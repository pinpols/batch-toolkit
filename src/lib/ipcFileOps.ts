import { Channel, invoke } from '@tauri-apps/api/core'

import { isTauriRuntime } from '@/lib/runtime'
import type {
  CleanFileReport,
  EncodingDetectResult,
  FileInspectOptions,
  GzipTransformReport,
  MergeOptions,
  MergeReport,
  MockGenerateOptions,
  MockGenerateReport,
  NormalizeOptions,
  NormalizeReport,
  ReconcileOptions,
  ReconcileReport,
  SplitOptions,
  SplitReport,
  TaskProgress,
  TranscodeOptions,
  TranscodeReport,
} from '@/types/toolkit'

type FileOpsProgressHandler = (progress: TaskProgress) => void

function makeProgressChannel(onProgress?: FileOpsProgressHandler): Channel<TaskProgress> {
  const channel = new Channel<TaskProgress>()
  if (onProgress) {
    channel.onmessage = onProgress
  }
  return channel
}

export async function cleanFile(
  taskId: string,
  path: string,
  cleanPath: string,
  badPath: string,
  options: FileInspectOptions,
  onProgress?: FileOpsProgressHandler,
): Promise<CleanFileReport> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockCleanFile(
      taskId,
      path,
      cleanPath,
      badPath,
      options,
      onProgress,
    )
  }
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
  onProgress?: FileOpsProgressHandler,
): Promise<NormalizeReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM3')).mockNormalizeFile(taskId, path, options, onProgress)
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
  onProgress?: FileOpsProgressHandler,
): Promise<SplitReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM3')).mockSplitFile(taskId, path, options, onProgress)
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
  onProgress?: FileOpsProgressHandler,
): Promise<MergeReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM3')).mockMergeFiles(taskId, options, onProgress)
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
  onProgress?: FileOpsProgressHandler,
): Promise<ReconcileReport> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockReconcileFiles(
      taskId,
      leftPath,
      rightPath,
      options,
      onProgress,
    )
  }
  return invoke<ReconcileReport>('cmd_reconcile_files', {
    taskId,
    leftPath,
    rightPath,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function generateMockFile(
  taskId: string,
  options: MockGenerateOptions,
  onProgress?: FileOpsProgressHandler,
): Promise<MockGenerateReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM3')).mockGenerateMockFile(taskId, options, onProgress)
  return invoke<MockGenerateReport>('cmd_generate_mock', {
    taskId,
    options,
    onProgress: makeProgressChannel(onProgress),
  })
}

export async function detectEncoding(path: string): Promise<EncodingDetectResult> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM3')).mockDetectEncoding(path)
  return invoke<EncodingDetectResult>('cmd_detect_encoding', { path })
}

export async function transcodeFile(
  taskId: string,
  path: string,
  options: TranscodeOptions,
  onProgress?: FileOpsProgressHandler,
): Promise<TranscodeReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockM3')).mockTranscodeFile(taskId, path, options, onProgress)
  return invoke<TranscodeReport>('cmd_transcode_file', {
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
  onProgress?: FileOpsProgressHandler,
): Promise<GzipTransformReport> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockCompressGzip(
      taskId,
      path,
      outputPath,
      generateChkFlag,
      onProgress,
    )
  }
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
  onProgress?: FileOpsProgressHandler,
): Promise<GzipTransformReport> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockDecompressGzip(
      taskId,
      path,
      outputPath,
      generateChkFlag,
      onProgress,
    )
  }
  return invoke<GzipTransformReport>('cmd_decompress_gzip', {
    taskId,
    path,
    outputPath,
    generateChk: generateChkFlag,
    onProgress: makeProgressChannel(onProgress),
  })
}
