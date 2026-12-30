import { simulateTask } from '@/lib/mockIpc'
import { mockWriteTextFile } from '@/lib/mockM2'
import type {
  BinFixedConvertOptions,
  BinFixedConvertReport,
  ColumnSplitOptions,
  ColumnSplitReport,
  CsvToJsonOptions,
  CsvToJsonReport,
  DelimitedAlignOptions,
  DelimitedAlignReport,
  FixedConvertOptions,
  FixedConvertReport,
  FixedWidthOptions,
  FixedWidthReport,
  HexDumpReport,
  HexDumpRow,
  JsonToCsvOptions,
  JsonToCsvReport,
} from '@/types/ops'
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

const MOCK_TOTAL_LINES = 120_000
const MOCK_BYTE_SIZE = 2_400_000

function fileNameOf(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() || path || 'sample.csv'
}

function baseNameOf(path: string): string {
  return fileNameOf(path).replace(/\.[^.]+$/, '') || 'sample'
}

function mockSha256(seedText: string): string {
  let seed = 2166136261
  let out = ''
  for (let i = 0; i < 64; i += 1) {
    const code = seedText.length > 0 ? seedText.charCodeAt(i % seedText.length) : 0
    seed = (Math.imul(seed, 33) + code + i) >>> 0
    out += (seed & 15).toString(16)
  }
  return out
}

export function mockPickMultipleFiles(): string[] {
  return ['/mock/orders-2026-11.csv', '/mock/orders-2026-12.csv']
}

export function mockDetectEncoding(_path: string): EncodingDetectResult {
  return { detected: 'UTF-8', hasBom: false, confidence: '高（模拟 IPC）' }
}

export function mockCleanFile(
  taskId: string,
  path: string,
  cleanPath: string,
  badPath: string,
  _options: FileInspectOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<CleanFileReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    cleanPath,
    badPath,
    totalLines: MOCK_TOTAL_LINES,
    cleanLines: MOCK_TOTAL_LINES - 1,
    badLines: 1,
    elapsedMs: 420,
  }))
}

export function mockNormalizeFile(
  taskId: string,
  path: string,
  options: NormalizeOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<NormalizeReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    outputPath: options.outputPath,
    totalLines: MOCK_TOTAL_LINES,
    bytesWritten: MOCK_BYTE_SIZE,
    strippedBom: options.stripUtf8Bom,
    elapsedMs: 260,
  }))
}

export function mockSplitFile(
  taskId: string,
  path: string,
  options: SplitOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<SplitReport> {
  const maxLines = Math.max(1, options.maxLines ?? 100_000)
  const shardCount = Math.max(1, Math.ceil(MOCK_TOTAL_LINES / maxLines))
  const base = baseNameOf(path)
  const shards = Array.from({ length: shardCount }, (_, index) => {
    const remaining = MOCK_TOTAL_LINES - index * maxLines
    const lineCount = Math.min(maxLines, remaining)
    const shardPath = `${options.outputDir}/${base}.part-${String(index + 1).padStart(3, '0')}.csv`
    return {
      path: shardPath,
      chkPath: options.generateChk ? `${shardPath}.chk` : null,
      lineCount,
      byteSize: Math.round((MOCK_BYTE_SIZE / MOCK_TOTAL_LINES) * lineCount),
    }
  })
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    sourceFile: path,
    totalLines: MOCK_TOTAL_LINES,
    shardCount,
    shards,
    elapsedMs: 480,
  }))
}

export function mockMergeFiles(
  taskId: string,
  options: MergeOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<MergeReport> {
  const inputCount = options.inputPaths.length
  const totalLines = MOCK_TOTAL_LINES * inputCount - Math.max(0, inputCount - 1)
  return simulateTask(taskId, MOCK_BYTE_SIZE * inputCount, totalLines, 4, onProgress, () => ({
    outputPath: options.outputPath,
    chkPath: options.generateChk ? `${options.outputPath}.chk` : null,
    inputCount,
    totalLines,
    totalBytes: MOCK_BYTE_SIZE * inputCount,
    elapsedMs: 520,
  }))
}

export function mockTranscodeFile(
  taskId: string,
  path: string,
  options: TranscodeOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<TranscodeReport> {
  const detectedEncoding = options.sourceEncoding === 'AUTO' ? 'GB18030' : options.sourceEncoding
  const bytesWritten = 2_360_000
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    inputPath: path,
    outputPath: options.outputPath,
    detectedEncoding,
    bytesRead: MOCK_BYTE_SIZE,
    bytesWritten,
    hadMalformedSequences: false,
    outputSha256: mockSha256(`${options.outputPath}:utf8`),
    chkPath: options.generateChk ? `${options.outputPath}.chk` : null,
    elapsedMs: 620,
  }))
}

export function mockCompressGzip(
  taskId: string,
  path: string,
  outputPath: string,
  generateChk: boolean,
  onProgress?: (progress: TaskProgress) => void,
): Promise<GzipTransformReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    inputPath: path,
    outputPath,
    inputBytes: MOCK_BYTE_SIZE,
    outputBytes: 420_000,
    outputSha256: mockSha256(`${path}:gzip`),
    chkPath: generateChk ? `${outputPath}.chk` : null,
    elapsedMs: 680,
  }))
}

export function mockDecompressGzip(
  taskId: string,
  path: string,
  outputPath: string,
  generateChk: boolean,
  onProgress?: (progress: TaskProgress) => void,
): Promise<GzipTransformReport> {
  return simulateTask(taskId, 420_000, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    inputPath: path,
    outputPath,
    inputBytes: 420_000,
    outputBytes: MOCK_BYTE_SIZE,
    outputSha256: mockSha256(`${path}:raw`),
    chkPath: generateChk ? `${outputPath}.chk` : null,
    elapsedMs: 520,
  }))
}

export function mockReconcileFiles(
  taskId: string,
  leftPath: string,
  rightPath: string,
  options: ReconcileOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<ReconcileReport> {
  const identical = rightPath === leftPath || rightPath.toLowerCase().includes('identical')
  const diffs = identical
    ? []
    : [
        {
          kind: 'VALUE_MISMATCH' as const,
          key: '1',
          leftLine: 2,
          rightLine: 3,
          detail:
            options.amountColumn != null && options.amountTolerance
              ? `同主键但金额差异超出容差 ${options.amountTolerance}`
              : '同主键但字段内容不一致',
        },
        {
          kind: 'LEFT_ONLY' as const,
          key: '9001',
          leftLine: 28,
          rightLine: null,
          detail: '仅左侧存在该主键',
        },
        {
          kind: 'RIGHT_ONLY' as const,
          key: '9002',
          leftLine: null,
          rightLine: 29,
          detail: '仅右侧存在该主键',
        },
      ]
  if (options.exportDiffPath) {
    const csv = [
      'key,leftLine,rightLine,detail',
      ...diffs.map(
        (item) => `${item.key},${item.leftLine ?? ''},${item.rightLine ?? ''},${item.detail}`,
      ),
    ].join('\n')
    mockWriteTextFile(options.exportDiffPath, csv)
  }
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    leftFile: leftPath,
    rightFile: rightPath,
    leftRecords: MOCK_TOTAL_LINES,
    rightRecords: MOCK_TOTAL_LINES,
    matchedCount: identical ? MOCK_TOTAL_LINES : MOCK_TOTAL_LINES - 4,
    leftOnlyCount: identical ? 0 : 1,
    rightOnlyCount: identical ? 0 : 1,
    mismatchCount: identical ? 0 : 2,
    duplicateLeftKeys: identical ? 0 : 2,
    duplicateRightKeys: identical ? 0 : 1,
    identical,
    keyLimitReached: false,
    elapsedMs: 860,
    exportedPath: options.exportDiffPath,
    diffs,
  }))
}

export function mockGenerateMockFile(
  taskId: string,
  options: MockGenerateOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<MockGenerateReport> {
  const rowCount = Math.max(1, options.rowCount)
  const injectedBadLines = options.badRowEvery > 0 ? Math.floor(rowCount / options.badRowEvery) : 0
  const byteSize = options.format === 'FIXED_WIDTH' ? rowCount * 49 : rowCount * 34
  return simulateTask(taskId, byteSize, rowCount, 4, onProgress, () => ({
    outputPath: options.outputPath,
    chkPath: options.generateChk ? `${options.outputPath}.chk` : null,
    totalLines: rowCount,
    injectedBadLines,
    byteSize,
    elapsedMs: 780,
  }))
}

export function mockAlignDelimitedFile(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  _options: DelimitedAlignOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<DelimitedAlignReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    sourcePath,
    outputPath,
    totalLines: MOCK_TOTAL_LINES,
    unchangedLines: MOCK_TOTAL_LINES - 200,
    paddedLines: 150,
    overflowFixedLines: 50,
    invalidUtf8Lines: 0,
    elapsedMs: 420,
  }))
}

export function mockCheckOrAlignFixedWidth(
  taskId: string,
  sourcePath: string,
  outputPath: string | null,
  options: FixedWidthOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<FixedWidthReport> {
  const expectedLineBytes = options.fields.reduce((sum, field) => sum + field.width, 0)
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    sourcePath,
    outputPath,
    expectedLineBytes,
    totalLines: MOCK_TOTAL_LINES,
    validLines: MOCK_TOTAL_LINES - 100,
    shortLines: 60,
    longLines: 40,
    fixedLines: outputPath ? 100 : 0,
    issues: [
      {
        lineNumber: 12,
        kind: 'FIXED_WIDTH_SHORT',
        detail: `模拟定长异常行：期望 ${expectedLineBytes}B`,
      },
    ],
    elapsedMs: 380,
  }))
}

export function mockConvertFixedDelimited(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  _options: FixedConvertOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<FixedConvertReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    sourcePath,
    outputPath,
    processedLines: MOCK_TOTAL_LINES,
    truncatedFields: 12,
    elapsedMs: 460,
  }))
}

export function mockSplitByColumn(
  taskId: string,
  sourcePath: string,
  outputDir: string,
  options: ColumnSplitOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<ColumnSplitReport> {
  const prefix = options.filePrefix || 'part_'
  const keys = ['北京', '上海', '深圳']
  const linesPerGroup = Math.floor((MOCK_TOTAL_LINES - 1) / keys.length)
  const groups = keys.map((key, index) => ({
    key,
    path: `${outputDir}/${prefix}${key}.csv`,
    lines:
      index === keys.length - 1
        ? MOCK_TOTAL_LINES - 1 - linesPerGroup * (keys.length - 1)
        : linesPerGroup,
  }))
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    sourcePath,
    outputDir,
    totalDataLines: MOCK_TOTAL_LINES - 1,
    groupCount: groups.length,
    groups,
    elapsedMs: 520,
  }))
}

export function mockJsonToCsv(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  _options: JsonToCsvOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<JsonToCsvReport> {
  return simulateTask(taskId, 980_000, 5000, 4, onProgress, () => ({
    sourcePath,
    outputPath,
    detectedFormat: sourcePath.toLowerCase().endsWith('.json') ? 'JSON_ARRAY' : 'JSONL',
    columns: ['id', 'name', 'amount'],
    writtenRows: 5000,
    skippedLines: 0,
    elapsedMs: 520,
  }))
}

export function mockCsvToJson(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: CsvToJsonOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<CsvToJsonReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    sourcePath,
    outputPath,
    outputFormat: options.outputArray ? 'JSON_ARRAY' : 'JSONL',
    writtenRecords: MOCK_TOTAL_LINES - 1,
    elapsedMs: 450,
  }))
}

export function mockConvertBinFixed(
  taskId: string,
  sourcePath: string,
  outputPath: string,
  options: BinFixedConvertOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<BinFixedConvertReport> {
  const recordByteWidth = options.fields.reduce((sum, field) => sum + field.width, 0)
  return simulateTask(taskId, MOCK_BYTE_SIZE, 5000, 4, onProgress, () => ({
    sourcePath,
    outputPath,
    recordByteWidth,
    processedRecords: 5000,
    trailingPartialBytes: 0,
    truncatedFields: 0,
    elapsedMs: 480,
  }))
}

export function mockPreviewHexDump(path: string, startOffset = 0, maxBytes = 256): HexDumpReport {
  const fileSizeBytes = MOCK_BYTE_SIZE
  const safeOffset = Math.max(0, startOffset)
  const bytesRead = Math.max(0, Math.min(maxBytes, fileSizeBytes - safeOffset))
  const rows: HexDumpRow[] = []
  const rowCount = Math.ceil(bytesRead / 16)
  for (let rowIndex = 0; rowIndex < rowCount; rowIndex += 1) {
    const offset = safeOffset + rowIndex * 16
    const byteCount = Math.min(16, bytesRead - rowIndex * 16)
    const bytes: number[] = []
    for (let i = 0; i < byteCount; i += 1) {
      bytes.push((offset + i) % 97)
    }
    const hexBytes = bytes.map((byte) => byte.toString(16).padStart(2, '0').toUpperCase()).join(' ')
    const asciiPreview = bytes
      .map((byte) => (byte >= 32 && byte <= 126 ? String.fromCharCode(byte) : '.'))
      .join('')
    rows.push({
      offset,
      offsetHex: `0x${offset.toString(16).padStart(8, '0').toUpperCase()}`,
      hexBytes,
      asciiPreview,
    })
  }
  const lower = path.toLowerCase()
  const magicHint = lower.endsWith('.gz')
    ? 'GZIP 压缩流（1F 8B）'
    : lower.endsWith('.bin') || lower.endsWith('.dat')
      ? '未识别二进制或定长记录数据'
      : 'UTF-8 文本 / CSV 数据'
  return { path, fileSizeBytes, startOffset: safeOffset, bytesRead, magicHint, rows }
}

export {
  mockApplyMcpSetup,
  mockGetMcpHostStatuses,
  mockPreviewMcpSetup,
  mockRunMcpDoctor,
  mockUninstallMcpSetup,
} from '@/lib/mockMcp'
