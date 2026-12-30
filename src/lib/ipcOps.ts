import { Channel, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

import { isTauriRuntime } from '@/lib/runtime'

import type {
  DeepLinkPayload,
  PlatformFileTemplatePage,
  PlatformLoginResult,
  PlatformSessionStatus,
  PlatformTenantSummary,
} from '@/types/platform'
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
  McpApplyResult,
  McpConfigScope,
  McpDataLevel,
  McpDoctorReport,
  McpHost,
  McpHostStatus,
  McpSetupPreview,
  McpSetupRequest,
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockAlignDelimitedFile(
      taskId,
      sourcePath,
      outputPath,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockCheckOrAlignFixedWidth(
      taskId,
      sourcePath,
      outputPath,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockConvertFixedDelimited(
      taskId,
      sourcePath,
      outputPath,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockSplitByColumn(
      taskId,
      sourcePath,
      outputDir,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM4')).mockAnalyzeLogFile(taskId, path, options, onProgress)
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM4')).mockSliceLogByTime(
      taskId,
      sourcePath,
      outputPath,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM4')).mockExtractLogTrace(
      taskId,
      sourcePath,
      outputPath,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime()) return (await import('@/lib/mockM4')).mockPreviewBatchRename(dir, options)
  return invoke<BatchRenamePreviewReport>('cmd_rename_preview', { dir, options })
}

export async function executeBatchRename(
  dir: string,
  options: BatchRenameOptions,
): Promise<BatchRenameExecuteReport> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM4')).mockExecuteBatchRename(dir, options)
  return invoke<BatchRenameExecuteReport>('cmd_rename_execute', { dir, options })
}

export async function undoBatchRename(
  journal: RenameJournalEntry[],
): Promise<BatchRenameExecuteReport> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM4')).mockUndoBatchRename(journal)
  return invoke<BatchRenameExecuteReport>('cmd_rename_undo', { journal })
}

export async function getLastRenameJournal(): Promise<RenameJournalEntry[]> {
  if (!isTauriRuntime()) return (await import('@/lib/mockM4')).mockGetLastRenameJournal()
  return invoke<RenameJournalEntry[]>('cmd_rename_last_journal')
}

export async function jsonToCsv(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: JsonToCsvOptions,
  onProgress?: (p: TaskProgress) => void,
): Promise<JsonToCsvReport> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockJsonToCsv(
      taskId,
      sourcePath,
      outputPath,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockCsvToJson(
      taskId,
      sourcePath,
      outputPath,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockConvertBinFixed(
      taskId,
      sourcePath,
      outputPath,
      options,
      onProgress,
    )
  }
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
  if (!isTauriRuntime())
    return (await import('@/lib/mockM3')).mockPreviewHexDump(path, startOffset, maxBytes)
  return invoke<HexDumpReport>('cmd_preview_hex', { path, startOffset, maxBytes })
}

export async function logFrontendEvent(
  level: 'info' | 'warn' | 'error',
  scope: string,
  message: string,
): Promise<void> {
  if (!isTauriRuntime()) return
  try {
    await invoke<void>('cmd_log_frontend_event', { level, scope, message })
  } catch {
    // 非 Tauri 预览环境静默跳过
  }
}

export async function getDiagnosticSummary(): Promise<DiagnosticSummary> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockGetDiagnosticSummary()
  return invoke<DiagnosticSummary>('cmd_get_diagnostic_summary')
}

export async function checkAppUpdate(endpoint?: string): Promise<AppUpdateCheckResult> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockCheckAppUpdate()
  return invoke<AppUpdateCheckResult>('cmd_check_app_update', { endpoint: endpoint ?? null })
}

export async function cleanupLocalData(alsoUninstallCli: boolean): Promise<LocalDataCleanupReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockIpc')).mockCleanupLocalData(alsoUninstallCli)
  return invoke<LocalDataCleanupReport>('cmd_cleanup_local_data', { alsoUninstallCli })
}

export async function openLocalDataDir(): Promise<string> {
  if (!isTauriRuntime()) return (await import('@/lib/mockIpc')).mockOpenLocalDataDir()
  return invoke<string>('cmd_open_local_data_dir')
}

export async function platformVerifyMfa(
  challengeId: string,
  code: string,
  trustDevice: boolean,
): Promise<PlatformLoginResult> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockPlatform')).mockPlatformVerifyMfa(challengeId, code)
  return invoke<PlatformLoginResult>('cmd_platform_verify_mfa', {
    challengeId,
    code,
    trustDevice,
  })
}

export async function platformCancelMfa(): Promise<void> {
  if (!isTauriRuntime()) {
    ;(await import('@/lib/mockPlatform')).mockPlatformCancelMfa()
    return
  }
  try {
    await invoke<void>('cmd_platform_cancel_mfa')
  } catch {
    // 非桌面环境静默跳过
  }
}

export async function platformLoadSavedPassword(
  baseUrl: string,
  username: string,
): Promise<string | null> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockPlatform')).mockPlatformLoadSavedPassword(baseUrl, username)
  try {
    return await invoke<string | null>('cmd_platform_load_saved_password', { baseUrl, username })
  } catch {
    return null
  }
}

export async function platformSavePassword(
  baseUrl: string,
  username: string,
  password: string,
): Promise<void> {
  if (!isTauriRuntime()) {
    await (await import('@/lib/mockPlatform')).mockPlatformSavePassword(baseUrl, username, password)
    return
  }
  await invoke<void>('cmd_platform_save_password', { baseUrl, username, password })
}

export async function platformDeleteSavedPassword(
  baseUrl: string,
  username: string,
): Promise<void> {
  if (!isTauriRuntime()) {
    await (await import('@/lib/mockPlatform')).mockPlatformDeleteSavedPassword(baseUrl, username)
    return
  }
  try {
    await invoke<void>('cmd_platform_delete_saved_password', { baseUrl, username })
  } catch {
    // 忽略非桌面环境或钥匙串未授权
  }
}

export async function platformListTenants(): Promise<PlatformTenantSummary[]> {
  if (!isTauriRuntime()) return (await import('@/lib/mockPlatform')).mockPlatformListTenants()
  return invoke<PlatformTenantSummary[]>('cmd_platform_list_tenants')
}

export async function platformSwitchTenant(tenantId: string): Promise<PlatformSessionStatus> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockPlatform')).mockPlatformSwitchTenant(tenantId)
  return invoke<PlatformSessionStatus>('cmd_platform_switch_tenant', { tenantId })
}

export async function platformListTemplates(
  keyword?: string,
  pageNo = 1,
  pageSize = 15,
): Promise<PlatformFileTemplatePage> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockPlatform')).mockPlatformListTemplates(keyword, pageNo, pageSize)
  }
  return invoke<PlatformFileTemplatePage>('cmd_platform_list_templates', {
    keyword: keyword?.trim() || null,
    pageNo,
    pageSize,
  })
}

export async function listenMenuAction(handlers: Record<string, () => void>): Promise<() => void> {
  if (!isTauriRuntime()) return () => {}
  try {
    return await listen<string>('ottok://menu-action', (event) => handlers[event.payload]?.())
  } catch {
    return () => {}
  }
}

export async function listenDeepLink(
  handler: (payload: DeepLinkPayload) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {}
  try {
    return await listen<DeepLinkPayload>('ottok://deep-link', (event) => handler(event.payload))
  } catch {
    return () => {}
  }
}

export async function getMcpHostStatuses(projectDir?: string | null): Promise<McpHostStatus[]> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockGetMcpHostStatuses(projectDir ?? null)
  }
  return invoke<McpHostStatus[]>('cmd_mcp_host_statuses', { projectDir: projectDir ?? null })
}

export async function previewMcpSetup(request: McpSetupRequest): Promise<McpSetupPreview> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockPreviewMcpSetup(request)
  }
  return invoke<McpSetupPreview>('cmd_mcp_setup_preview', { request })
}

export async function applyMcpSetup(request: McpSetupRequest): Promise<McpApplyResult> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockApplyMcpSetup(request)
  }
  return invoke<McpApplyResult>('cmd_mcp_setup_apply', { request })
}

export async function uninstallMcpSetup(
  host: McpHost,
  scope: McpConfigScope,
  projectDir?: string | null,
): Promise<McpApplyResult> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockUninstallMcpSetup(host, scope, projectDir ?? null)
  }
  return invoke<McpApplyResult>('cmd_mcp_setup_uninstall', {
    host,
    scope,
    projectDir: projectDir ?? null,
  })
}

export async function runMcpDoctor(
  allowDirs: string[],
  dataLevel: McpDataLevel,
  projectDir?: string | null,
): Promise<McpDoctorReport> {
  if (!isTauriRuntime()) {
    return (await import('@/lib/mockM3')).mockRunMcpDoctor(allowDirs, dataLevel, projectDir ?? null)
  }
  return invoke<McpDoctorReport>('cmd_mcp_doctor', {
    allowDirs,
    dataLevel,
    projectDir: projectDir ?? null,
  })
}
