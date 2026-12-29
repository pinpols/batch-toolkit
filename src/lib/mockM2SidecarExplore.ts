import { simulateTask } from '@/lib/mockIpc'
import {
  fileNameOf,
  MOCK_BYTE_SIZE,
  MOCK_TOTAL_LINES,
  mockSha256,
  mockWriteTextFile,
  readMockStorage,
  writeMockStorage,
} from '@/lib/mockM2Common'
import type {
  ChkGenerateOptions,
  ChkManifest,
  ChkVerifyResult,
  DirectoryChkVerifyReport,
  FilePreview,
  FileSearchOptions,
  FileSearchReport,
  TaskProgress,
} from '@/types/toolkit'

const MOCK_CHK_KEY = 'ottok.mock.chk'

function mockDataLine(lineNumber: number): string {
  if (lineNumber === 1) return 'id,name,phone,amount,city'
  if (lineNumber === 4) return '4,bad-row,oops'
  const city = lineNumber % 3 === 1 ? '北京' : lineNumber % 3 === 2 ? '深圳' : '上海'
  const phone = `1380000${String(lineNumber % 10000).padStart(4, '0')}`
  return `${lineNumber},user-${lineNumber},${phone},${(lineNumber * 1.25).toFixed(2)},${city}`
}

export function mockPreviewLines(path: string, startLine = 1, limit = 50): FilePreview {
  const safeStart = Math.max(1, startLine)
  const safeLimit = Math.max(1, limit)
  const end = Math.min(MOCK_TOTAL_LINES, safeStart + safeLimit - 1)
  const lines: string[] = []
  for (let lineNumber = safeStart; lineNumber <= end; lineNumber += 1) {
    lines.push(mockDataLine(lineNumber))
  }
  return {
    fileName: fileNameOf(path),
    startLine: safeStart,
    lines,
    hasMore: end < MOCK_TOTAL_LINES,
  }
}

export function mockPreviewTail(path: string, limit = 50): FilePreview {
  const safeLimit = Math.max(1, limit)
  const startLine = Math.max(1, MOCK_TOTAL_LINES - safeLimit + 1)
  return mockPreviewLines(path, startLine, safeLimit)
}

export async function mockSearchFile(
  taskId: string,
  path: string,
  options: FileSearchOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<FileSearchReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 6, onProgress, () => {
    const needle = options.caseSensitive ? options.query : options.query.toLowerCase()
    const maxMatches = options.maxMatches ?? 100
    const matches: Array<{ lineNumber: number; byteOffset: number; preview: string }> = []
    for (
      let lineNumber = 1;
      lineNumber <= MOCK_TOTAL_LINES && matches.length < maxMatches;
      lineNumber += 1
    ) {
      if (lineNumber > 5000 && lineNumber < MOCK_TOTAL_LINES) continue
      const line = mockDataLine(lineNumber)
      let haystack = line
      if (options.columnIndex != null) {
        const cells = line.split(options.delimiter || ',')
        haystack = cells[options.columnIndex] ?? ''
      }
      const matched = options.caseSensitive
        ? haystack.includes(needle)
        : haystack.toLowerCase().includes(needle)
      if (matched) {
        matches.push({ lineNumber, byteOffset: lineNumber * 24, preview: line })
      }
    }
    if (options.exportPath) {
      mockWriteTextFile(options.exportPath, matches.map((match) => match.preview).join('\n'))
    }
    return {
      fileName: fileNameOf(path),
      scannedLines: MOCK_TOTAL_LINES,
      totalMatches: matches.length,
      elapsedMs: 420,
      exportedPath: options.exportPath,
      matches,
    }
  })
}

function readChkStore(): Record<string, ChkManifest> {
  const raw = readMockStorage(MOCK_CHK_KEY)
  if (!raw) return {}
  try {
    const parsed = JSON.parse(raw) as unknown
    return parsed && typeof parsed === 'object' ? (parsed as Record<string, ChkManifest>) : {}
  } catch {
    return {}
  }
}

function writeChkStore(store: Record<string, ChkManifest>): void {
  writeMockStorage(MOCK_CHK_KEY, JSON.stringify(store))
}

function buildMockManifest(path: string, schemaVersion?: string | null): ChkManifest {
  return {
    schemaVersion: schemaVersion || 'file-sidecar-manifest-v1',
    fileName: fileNameOf(path),
    sizeBytes: MOCK_BYTE_SIZE,
    checksumType: 'SHA-256',
    checksumValue: mockSha256(path),
    checksumScope: 'RAW_OBJECT',
    recordCount: MOCK_TOTAL_LINES,
    generatedAt: new Date().toISOString(),
  }
}

export function mockGenerateChk(
  taskId: string,
  path: string,
  options: ChkGenerateOptions = {},
  onProgress?: (progress: TaskProgress) => void,
): Promise<[string, ChkManifest]> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 5, onProgress, () => {
    const base = buildMockManifest(path, options.schemaVersion)
    const manifest: ChkManifest = {
      ...base,
      bizDate: options.bizDate ?? null,
      batchNo: options.batchNo ?? null,
      tenantId: options.tenantId ?? null,
      fileGroupCode: options.fileGroupCode ?? null,
      generatedAt: options.generatedAt ?? base.generatedAt,
    }
    const store = readChkStore()
    store[path] = manifest
    writeChkStore(store)
    const chkPath = options.outputPath || `${path}.chk`
    mockWriteTextFile(chkPath, JSON.stringify(manifest, null, 2))
    return [chkPath, manifest]
  })
}

export function mockVerifyChk(
  taskId: string,
  path: string,
  chkPath: string | null = null,
  onProgress?: (progress: TaskProgress) => void,
): Promise<ChkVerifyResult> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 5, onProgress, () => {
    const store = readChkStore()
    const expected = store[path] ?? buildMockManifest(path)
    const tampered = path.toLowerCase().includes('tamper')
    const actual: ChkManifest = {
      ...expected,
      checksumValue: tampered ? 'f'.repeat(64) : mockSha256(path),
      sizeBytes: tampered ? expected.sizeBytes + 1 : expected.sizeBytes,
    }
    const mismatches: string[] = []
    if (expected.checksumValue.toLowerCase() !== actual.checksumValue.toLowerCase()) {
      mismatches.push('SHA-256 摘要不一致（样例文件在生成清单后已被篡改）')
    }
    if (expected.sizeBytes !== actual.sizeBytes) {
      mismatches.push(`文件大小不一致：清单 ${expected.sizeBytes} B，实际 ${actual.sizeBytes} B`)
    }
    return {
      valid: mismatches.length === 0,
      chkPath: chkPath || `${path}.chk`,
      expected,
      actual,
      mismatches,
    }
  })
}

export async function mockVerifyDirectoryChk(
  taskId: string,
  dir: string,
): Promise<DirectoryChkVerifyReport> {
  const files = ['orders-2026-12.csv', 'customers-2026-12.csv', 'refunds-2026-12.csv']
  const items = files.map((fileName) => ({
    fileName,
    filePath: `${dir}/${fileName}`,
    chkPath: `${dir}/${fileName}.chk`,
    status: 'VERIFIED' as const,
    sizeBytes: MOCK_BYTE_SIZE,
    detail: 'SHA-256、字节数、文件名与记录数全部一致',
  }))
  await new Promise((resolve) => globalThis.setTimeout(resolve, 320))
  void taskId
  return {
    directory: dir,
    totalFiles: items.length,
    verifiedCount: items.length,
    missingChkCount: 0,
    failedCount: 0,
    allVerified: true,
    items,
  }
}
