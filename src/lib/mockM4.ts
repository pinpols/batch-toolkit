import { simulateTask } from '@/lib/mockIpc'
import { mockWriteTextFile } from '@/lib/mockM2'
import type {
  BatchRenameExecuteReport,
  BatchRenameOptions,
  BatchRenamePreviewReport,
  LogAnalyzeOptions,
  LogAnalyzeReport,
  LogTimeSliceOptions,
  LogTimeSliceReport,
  LogTraceExtractOptions,
  LogTraceExtractReport,
  RenameJournalEntry,
  RenamePlanItem,
} from '@/types/ops'
import type { OttokRecipe, RecipeRunReport, RecipeStep, TaskProgress } from '@/types/toolkit'

const MOCK_TOTAL_LINES = 120_000
const MOCK_BYTE_SIZE = 2_400_000
const RENAME_FILES_KEY = 'ottok.mock.rename.files'
const RENAME_JOURNAL_KEY = 'ottok.mock.rename.journal'
const DEFAULT_MOCK_FILES = ['orders-2026-12.csv', 'customers-2026-12.csv', 'refund log.txt']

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

function fileNameOf(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() || path || 'sample.csv'
}

function stepLabel(kind: RecipeStep['kind']): string {
  switch (kind) {
    case 'TRANSCODE':
      return 'TRANSCODE 编码转换'
    case 'NORMALIZE':
      return 'NORMALIZE 换行规范化'
    case 'CLEAN':
      return 'CLEAN 坏行分离'
    case 'MASK':
      return 'MASK 敏感信息脱敏'
    case 'SPLIT':
      return 'SPLIT 大文件拆分'
    case 'COMPRESS_GZIP':
      return 'COMPRESS_GZIP 压缩'
    case 'GENERATE_CHK':
      return 'GENERATE_CHK 生成清单'
  }
}

function stepSummary(kind: RecipeStep['kind']): string {
  switch (kind) {
    case 'TRANSCODE':
      return '模拟转码完成：统一输出 UTF-8'
    case 'NORMALIZE':
      return '模拟规范化完成：已清理 BOM 并统一换行'
    case 'CLEAN':
      return '模拟清理完成：正常行与坏行已分离'
    case 'MASK':
      return '模拟脱敏完成：敏感列已替换'
    case 'SPLIT':
      return '模拟拆分完成：已按行数生成分片与 .chk'
    case 'COMPRESS_GZIP':
      return '模拟压缩完成：已输出 .gz 与 .chk'
    case 'GENERATE_CHK':
      return '模拟校验清单完成：已计算 SHA-256'
  }
}

export function mockRunRecipe(
  taskId: string,
  path: string,
  outputDir: string,
  recipe: OttokRecipe,
  onProgress?: (progress: TaskProgress) => void,
): Promise<RecipeRunReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => {
    const stepResults = recipe.steps.map((step, idx) => ({
      stepIndex: idx + 1,
      stepName: stepLabel(step.kind),
      outputPath: `${outputDir}/${fileNameOf(path)}.step${idx + 1}.${step.kind.toLowerCase()}`,
      summary: stepSummary(step.kind),
      elapsedMs: 160 + idx * 40,
    }))
    const elapsedMs = stepResults.reduce((sum, item) => sum + item.elapsedMs, 0) + 60
    return {
      recipeName: recipe.name,
      inputPath: path,
      finalOutputPath: stepResults.at(-1)?.outputPath ?? path,
      stepResults,
      elapsedMs,
    }
  })
}

export function mockAnalyzeLogFile(
  taskId: string,
  path: string,
  options: LogAnalyzeOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<LogAnalyzeReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => {
    const topN = Math.max(1, Math.min(20, options.topN ?? 20))
    const minuteBuckets = [
      {
        minute: '2026-12-26 02:10',
        totalEvents: 4800,
        errorCount: 6,
        warnCount: 24,
        infoCount: 4770,
        firstErrorLine: 18,
        firstErrorOffset: 1024,
      },
      {
        minute: '2026-12-26 02:11',
        totalEvents: 4200,
        errorCount: 2,
        warnCount: 10,
        infoCount: 4188,
        firstErrorLine: 320,
        firstErrorOffset: 20480,
      },
      {
        minute: '2026-12-26 02:12',
        totalEvents: 3600,
        errorCount: 0,
        warnCount: 4,
        infoCount: 3596,
        firstErrorLine: null,
        firstErrorOffset: null,
      },
    ]
    const topErrors = [
      {
        fingerprint: 'java.lang.NullPointerException: order #',
        count: 7,
        firstSeen: '2026-12-26 02:10:03',
        lastSeen: '2026-12-26 02:11:48',
        sampleLine: 18,
        sampleOffset: 1024,
        sampleSnippet:
          '2026-12-26 02:10:03 ERROR [worker-1] java.lang.NullPointerException: order 1024\n\tat com.otter.OrderService.submit(OrderService.java:88)',
      },
      {
        fingerprint: 'java.sql.SQLTimeoutException: pool exhausted',
        count: 1,
        firstSeen: '2026-12-26 02:11:12',
        lastSeen: '2026-12-26 02:11:12',
        sampleLine: 320,
        sampleOffset: 20480,
        sampleSnippet:
          '2026-12-26 02:11:12 ERROR [worker-3] java.sql.SQLTimeoutException: pool exhausted',
      },
    ].slice(0, topN)
    return {
      path,
      fileSizeBytes: MOCK_BYTE_SIZE,
      totalLines: MOCK_TOTAL_LINES,
      totalEvents: 12_600,
      errorEvents: 8,
      warnEvents: 38,
      infoEvents: 12_554,
      debugEvents: 0,
      multilineEvents: 12,
      firstTimestamp: '2026-12-26 02:10:00',
      lastTimestamp: '2026-12-26 02:12:59',
      minuteBuckets,
      topErrors,
      elapsedMs: 860,
    }
  })
}

export function mockSliceLogByTime(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: LogTimeSliceOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<LogTimeSliceReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 3, onProgress, () => {
    const matchedLines = 512
    mockWriteTextFile(
      outputPath,
      `# 模拟日志切片 ${options.startTime} ~ ${options.endTime}\n` +
        Array.from({ length: 12 }, (_, idx) => `event-${idx + 1} slice sample`).join('\n'),
    )
    return {
      sourcePath,
      outputPath,
      usedBinarySearch: !options.forceLinear,
      startByteOffset: 1024,
      endByteOffset: 18_432,
      matchedLines,
      outputBytes: 18_432,
      elapsedMs: 420,
    }
  })
}

export function mockExtractLogTrace(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: LogTraceExtractOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<LogTraceExtractReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 3, onProgress, () => {
    const hasFilter = options.keywords.length > 0 || (options.levels?.length ?? 0) > 0
    const matchedEvents = hasFilter
      ? Math.max(1, options.keywords.length + (options.levels?.length ?? 0))
      : 0
    const limitedEvents =
      options.maxEvents && options.maxEvents > 0
        ? Math.min(matchedEvents, options.maxEvents)
        : matchedEvents
    const writtenLines = limitedEvents * 3
    mockWriteTextFile(
      outputPath,
      `# 模拟链路日志 ${options.keywords.join(', ')}\n` +
        Array.from({ length: Math.max(1, Math.min(writtenLines, 12)) }, (_, idx) => {
          return `trace-event-${idx + 1}`
        }).join('\n'),
    )
    return {
      sourcePath,
      outputPath,
      scannedLines: MOCK_TOTAL_LINES,
      matchedEvents: limitedEvents,
      writtenLines,
      elapsedMs: 520,
    }
  })
}

function readRenameFiles(): Record<string, string[]> {
  const raw = readStorage(RENAME_FILES_KEY)
  if (!raw) return {}
  try {
    const parsed = JSON.parse(raw) as unknown
    return parsed && typeof parsed === 'object' ? (parsed as Record<string, string[]>) : {}
  } catch {
    return {}
  }
}

function writeRenameFiles(store: Record<string, string[]>): void {
  writeStorage(RENAME_FILES_KEY, JSON.stringify(store))
}

function readJournal(): RenameJournalEntry[] {
  const raw = readStorage(RENAME_JOURNAL_KEY)
  if (!raw) return []
  try {
    const parsed = JSON.parse(raw) as unknown
    return Array.isArray(parsed) ? (parsed as RenameJournalEntry[]) : []
  } catch {
    return []
  }
}

function writeJournal(journal: RenameJournalEntry[]): void {
  writeStorage(RENAME_JOURNAL_KEY, JSON.stringify(journal))
}

function filesForDir(dir: string): string[] {
  const store = readRenameFiles()
  if (!Array.isArray(store[dir])) {
    store[dir] = [...DEFAULT_MOCK_FILES]
    writeRenameFiles(store)
  }
  return [...store[dir]].sort()
}

function todayDateLabel(label?: string): string {
  if (label && label.trim()) return label.trim()
  const now = new Date()
  return `${now.getUTCFullYear()}${String(now.getUTCMonth() + 1).padStart(2, '0')}${String(
    now.getUTCDate(),
  ).padStart(2, '0')}`
}

function splitFileName(name: string): { stem: string; extWithDot: string } {
  const dot = name.lastIndexOf('.')
  if (dot <= 0) return { stem: name, extWithDot: '' }
  return { stem: name.slice(0, dot), extWithDot: name.slice(dot) }
}

function fillTemplate(template: string, seq: number): string {
  return template
    .replace(/\{seq:0(\d)\}/g, (_match, width: string) => String(seq).padStart(Number(width), '0'))
    .replace(/\{seq\}/g, String(seq))
}

function planRename(dir: string, options: BatchRenameOptions): BatchRenamePreviewReport {
  const names = filesForDir(dir)
  const dateValue = todayDateLabel(options.dateLabel)
  const exts = new Set(
    (options.extensions ?? [])
      .map((ext) => ext.trim().replace(/^\./, '').toLowerCase())
      .filter(Boolean),
  )
  let regex: RegExp | null = null
  if (options.useRegex && options.find) {
    try {
      regex = new RegExp(options.find, 'g')
    } catch (error) {
      throw new Error(`正则表达式无效: ${String(error)}`, { cause: error })
    }
  }

  const filtered = names.filter((name) => {
    if (name.startsWith('.')) return false
    if (exts.size === 0) return true
    const { extWithDot } = splitFileName(name)
    return exts.has(extWithDot.slice(1).toLowerCase())
  })

  const seqStart = Math.max(0, options.seqStart ?? 1)
  const rawPlans = filtered.map((oldName, idx) => {
    const { stem, extWithDot } = splitFileName(oldName)
    const seq = seqStart + idx
    let newName: string
    if (options.template && options.template.trim()) {
      const filled = fillTemplate(options.template.trim(), seq)
        .replaceAll('{name}', stem)
        .replaceAll('{ext}', extWithDot)
        .replaceAll('{date}', dateValue)
      newName =
        !options.template.includes('{ext}') && extWithDot ? `${filled}${extWithDot}` : filled
    } else {
      let updatedStem = stem
      if (regex) {
        updatedStem = updatedStem.replace(regex, options.replace ?? '')
      } else if (options.find) {
        updatedStem = updatedStem.split(options.find).join(options.replace ?? '')
      }
      newName = `${options.prefix ?? ''}${updatedStem}${options.suffix ?? ''}${extWithDot}`
    }
    if (options.caseMode === 'LOWER') newName = newName.toLowerCase()
    else if (options.caseMode === 'UPPER') newName = newName.toUpperCase()
    return { oldName, newName }
  })

  const targetCounts = new Map<string, number>()
  for (const plan of rawPlans) {
    const key = plan.newName.toLowerCase()
    targetCounts.set(key, (targetCounts.get(key) ?? 0) + 1)
  }
  const sourceSet = new Set(names.map((name) => name.toLowerCase()))

  let changedFiles = 0
  let conflictCount = 0
  const items: RenamePlanItem[] = rawPlans.map(({ oldName, newName }) => {
    const changed = oldName !== newName
    const lower = newName.toLowerCase()
    let conflict: string | null = null
    if (!newName.trim()) conflict = '目标文件名为空'
    else if (
      newName.includes('/') ||
      newName.includes('\\') ||
      newName === '.' ||
      newName === '..'
    ) {
      conflict = '目标文件名包含非法路径分隔符'
    } else if ((targetCounts.get(lower) ?? 0) > 1) {
      conflict = '批内存在多个文件映射到相同目标文件名'
    } else if (changed && sourceSet.has(lower) && lower !== oldName.toLowerCase()) {
      // 目标名与目录内其他文件同名，交由执行期按两阶段交换处理（模拟允许）
      conflict = null
    }
    if (changed && conflict === null) changedFiles += 1
    if (conflict !== null) conflictCount += 1
    return {
      oldPath: `${dir}/${oldName}`,
      newPath: `${dir}/${newName}`,
      oldName,
      newName,
      changed,
      conflict,
    }
  })

  return {
    directory: dir,
    totalFiles: items.length,
    changedFiles,
    conflictCount,
    items,
  }
}

export async function mockPreviewBatchRename(
  dir: string,
  options: BatchRenameOptions,
): Promise<BatchRenamePreviewReport> {
  return planRename(dir, options)
}

export async function mockExecuteBatchRename(
  dir: string,
  options: BatchRenameOptions,
): Promise<BatchRenameExecuteReport> {
  const preview = planRename(dir, options)
  if (preview.conflictCount > 0) {
    throw new Error(`存在 ${preview.conflictCount} 项重命名冲突，请先调整规则后再执行`)
  }
  const pairs = preview.items.filter((item) => item.changed)
  const journal: RenameJournalEntry[] = pairs.map((item) => ({
    fromPath: item.oldPath,
    toPath: item.newPath,
  }))
  const store = readRenameFiles()
  const remaining = store[dir] ?? filesForDir(dir)
  store[dir] = remaining.map((name) => {
    const item = pairs.find((candidate) => candidate.oldName === name)
    return item ? item.newName : name
  })
  writeRenameFiles(store)
  writeJournal(journal)
  return {
    renamedCount: journal.length,
    skippedCount: preview.totalFiles - pairs.length,
    journal,
  }
}

export async function mockUndoBatchRename(
  journal: RenameJournalEntry[],
): Promise<BatchRenameExecuteReport> {
  if (journal.length === 0) {
    return { renamedCount: 0, skippedCount: 0, journal: [] }
  }
  const store = readRenameFiles()
  for (const entry of journal) {
    const dir = entry.fromPath.slice(0, Math.max(0, entry.fromPath.lastIndexOf('/')))
    const fromName = fileNameOf(entry.fromPath)
    const toName = fileNameOf(entry.toPath)
    const names = store[dir] ?? filesForDir(dir)
    store[dir] = names.map((name) => (name === toName ? fromName : name))
  }
  writeRenameFiles(store)
  writeJournal([])
  return {
    renamedCount: journal.length,
    skippedCount: 0,
    journal: [],
  }
}

export async function mockGetLastRenameJournal(): Promise<RenameJournalEntry[]> {
  return readJournal()
}
