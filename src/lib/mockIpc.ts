import type { AppUpdateCheckResult, DiagnosticSummary, LocalDataCleanupReport } from '@/types/ops'
import type {
  CliInstallResult,
  CliInstallStatus,
  DeepLinkPayload,
  FileInspectReport,
  FileSniffResult,
  InterruptedTask,
  MaskOptions,
  MaskReport,
  PlatformSessionStatus,
  TaskHistoryRecord,
} from '@/types/toolkit'
import type { TaskProgress } from '@/types/toolkit'

const HISTORY_KEY = 'ottok.mock.taskHistory'
const INTERRUPTED_KEY = 'ottok.mock.interrupted'
const CLI_INSTALLED_KEY = 'ottok.mock.cliInstalled'

const runningTasks = new Set<string>()
const cancelledTasks = new Set<string>()

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => globalThis.setTimeout(resolve, ms))
}

function readStorage(key: string): string | null {
  try {
    return window.localStorage.getItem(key)
  } catch {
    return null
  }
}

function writeStorage(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value)
  } catch {
    // 浏览器隐私模式或受限存储环境忽略
  }
}

function readJsonArray<T>(key: string): T[] {
  const raw = readStorage(key)
  if (!raw) return []
  try {
    const parsed = JSON.parse(raw) as unknown
    return Array.isArray(parsed) ? (parsed as T[]) : []
  } catch {
    return []
  }
}

export function mockPickLocalFile(): string {
  return '/mock/orders-2026-12.csv'
}

export function mockSniffFile(path: string): FileSniffResult {
  const fileName = path.split(/[\\/]/).filter(Boolean).pop() || path || 'sample.csv'
  const isChkFile = fileName.toLowerCase().endsWith('.chk')
  return {
    fileName,
    byteSize: isChkFile ? 412 : 2_400_000,
    isChkFile,
    pairedChkPath: isChkFile ? path : `${path}.chk`,
    pairedDataPath: isChkFile ? path.slice(0, -4) : null,
    hasUtf8Bom: false,
    lineEnding: 'LF',
    suggestedDelimiter: ',',
    suggestedFixedByteWidth: null,
    estimatedColumns: 5,
    sampleLines: 6,
  }
}

export function mockCancelTask(taskId: string): boolean {
  if (!runningTasks.has(taskId)) return false
  cancelledTasks.add(taskId)
  return true
}

export async function simulateTask<T>(
  taskId: string,
  totalBytes: number,
  totalLines: number,
  steps: number,
  onProgress: ((progress: TaskProgress) => void) | undefined,
  buildResult: () => T,
): Promise<T> {
  runningTasks.add(taskId)
  const startedAt = Date.now()
  try {
    for (let step = 1; step <= steps; step += 1) {
      await sleep(140)
      if (cancelledTasks.has(taskId)) {
        throw new Error('任务已取消')
      }
      const ratio = step / steps
      const bytesProcessed = Math.round(totalBytes * ratio)
      const elapsedSec = Math.max(0.001, (Date.now() - startedAt) / 1000)
      onProgress?.({
        bytesProcessed,
        totalBytes,
        linesProcessed: Math.round(totalLines * ratio),
        throughputMbS: Number((bytesProcessed / 1048576 / elapsedSec).toFixed(2)),
        done: step === steps,
      })
    }
    return buildResult()
  } finally {
    runningTasks.delete(taskId)
    cancelledTasks.delete(taskId)
  }
}

export async function mockInspectFile(
  taskId: string,
  path: string,
  onProgress?: (progress: TaskProgress) => void,
): Promise<FileInspectReport> {
  const sniff = mockSniffFile(path)
  return simulateTask(taskId, sniff.byteSize, 120_000, 12, onProgress, () => ({
    fileName: sniff.fileName,
    byteSize: sniff.byteSize,
    lineCount: 120_000,
    blankLines: 0,
    sha256: 'a'.repeat(64),
    hasUtf8Bom: false,
    lineEnding: 'LF',
    invalidUtf8Lines: 0,
    formatMismatchLines: 1,
    expectedColumns: 5,
    elapsedMs: 1800,
    throughputMbS: 18.6,
    issues: [
      {
        lineNumber: 4,
        kind: 'COLUMN_COUNT_MISMATCH',
        detail: '模拟异常行：第 4 行期望 5 列，实际 3 列',
      },
    ],
    healthy: false,
  }))
}

export async function mockMaskFile(
  taskId: string,
  path: string,
  options: MaskOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<MaskReport> {
  const sniff = mockSniffFile(path)
  const dataLines = options.hasHeader ? 119_999 : 120_000
  const hitColumns = options.rules.filter(
    (rule) => rule.columnIndex >= 0 && rule.columnIndex < 5,
  ).length
  return simulateTask(taskId, sniff.byteSize, 120_000, 12, onProgress, () => ({
    outputPath: options.outputPath,
    chkPath: options.generateChk ? `${options.outputPath}.chk` : null,
    totalLines: 120_000,
    maskedCells: hitColumns * dataLines,
    elapsedMs: 1500,
  }))
}

export function mockListTaskHistory(limit: number): TaskHistoryRecord[] {
  return readJsonArray<TaskHistoryRecord>(HISTORY_KEY).slice(0, limit)
}

export function mockAppendTaskHistory(record: TaskHistoryRecord): void {
  const next = [record, ...readJsonArray<TaskHistoryRecord>(HISTORY_KEY)].slice(0, 500)
  writeStorage(HISTORY_KEY, JSON.stringify(next))
}

export function mockClearTaskHistory(): void {
  try {
    window.localStorage.removeItem(HISTORY_KEY)
  } catch {
    // 忽略受限存储环境
  }
}

export function mockSyncActiveTasks(tasks: InterruptedTask[]): void {
  writeStorage(INTERRUPTED_KEY, JSON.stringify(tasks))
}

export function mockTakeInterruptedTasks(): InterruptedTask[] {
  const tasks = readJsonArray<InterruptedTask>(INTERRUPTED_KEY)
  try {
    window.localStorage.removeItem(INTERRUPTED_KEY)
  } catch {
    // 忽略受限存储环境
  }
  return tasks
}

export function mockTakeInitialDeepLink(): DeepLinkPayload | null {
  return null
}

export function mockTakeInitialLaunchFile(): string | null {
  return null
}

export function mockRevealInFolder(_path: string): void {
  // 浏览器预览没有访达 / 资源管理器，静默忽略
}

export function mockGetPlatformStatus(): PlatformSessionStatus {
  return { connected: false, baseUrl: null, username: null, tenantId: null, authorities: [] }
}

export function mockGetCliInstallStatus(): CliInstallStatus {
  const installed = readStorage(CLI_INSTALLED_KEY) === '1'
  return {
    platform: 'browser-preview',
    targetDir: '~/.local/bin',
    targetBin: '~/.local/bin/ottok',
    installed,
    inPath: installed,
    sourceFound: true,
  }
}

export function mockInstallCli(): CliInstallResult {
  writeStorage(CLI_INSTALLED_KEY, '1')
  return {
    installed: true,
    targetBin: '~/.local/bin/ottok',
    pathUpdated: true,
    message: '模拟 IPC：已将 ottok 安装至当前用户 PATH（浏览器预览不写入真实系统）。',
  }
}

export function mockUninstallCli(): CliInstallResult {
  try {
    window.localStorage.removeItem(CLI_INSTALLED_KEY)
  } catch {
    // 忽略受限存储环境
  }
  return {
    installed: false,
    targetBin: '~/.local/bin/ottok',
    pathUpdated: true,
    message: '模拟 IPC：已移除 ottok 命令行入口。',
  }
}

export function mockGetDiagnosticSummary(): DiagnosticSummary {
  return {
    appVersion: '0.1.0-preview',
    os: 'browser',
    arch: 'mock',
    cpuCores: 4,
    logDir: '/mock/.ottok/logs',
    logFile: '/mock/.ottok/logs/ottok.log',
    logSizeBytes: 2048,
    recentTaskCount: mockListTaskHistory(100).length,
    summaryText: '[OttoK preview] 浏览器模拟 IPC 环境，无真实系统日志。',
  }
}

export function mockCheckAppUpdate(): AppUpdateCheckResult {
  return {
    currentVersion: '0.1.0',
    latestVersion: '0.1.0',
    hasUpdate: false,
    releaseUrl: 'https://github.com/pinpols/batch-toolkit/releases',
    notes: '浏览器模拟 IPC 预览',
  }
}

export function mockCleanupLocalData(alsoUninstallCli: boolean): LocalDataCleanupReport {
  const removedFiles = ['/mock/.ottok/history.jsonl']
  try {
    window.localStorage.removeItem(HISTORY_KEY)
    window.localStorage.removeItem(INTERRUPTED_KEY)
    if (alsoUninstallCli) window.localStorage.removeItem(CLI_INSTALLED_KEY)
  } catch {
    // 忽略受限存储环境
  }
  return {
    dataDir: '/mock/.ottok',
    logDir: '/mock/.ottok/logs',
    removedFiles,
    cliUninstalled: alsoUninstallCli,
    platform: 'browser-preview',
    message: alsoUninstallCli
      ? `已清理 ${removedFiles.length} 项本地状态与日志文件，并已卸载 ottok 命令行及 PATH 配置；现在可将 OttoK.app 拖入废纸篓完成卸载。`
      : `已清理 ${removedFiles.length} 项本地状态与日志文件，未影响任何业务文件。`,
  }
}

export function mockOpenLocalDataDir(): string {
  return '/mock/.ottok'
}

export function mockSyncWindowTheme(_mode: 'system' | 'light' | 'dark'): void {
  // 浏览器预览无需同步原生窗口主题
}
