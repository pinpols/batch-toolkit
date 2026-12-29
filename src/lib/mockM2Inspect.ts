import { simulateTask } from '@/lib/mockIpc'
import {
  fileNameOf,
  MOCK_BYTE_SIZE,
  MOCK_TOTAL_LINES,
  mockSchemaContract,
  mockSha256,
} from '@/lib/mockM2Common'
import type {
  DirectoryInspectReport,
  FileProfileReport,
  GzipInspectOptions,
  GzipInspectReport,
  JsonlInspectReport,
  OttokSchemaContract,
  ProfileOptions,
  RulesValidateOptions,
  RulesValidateReport,
  SchemaValidateReport,
  TaskProgress,
} from '@/types/toolkit'

export function mockInspectGzip(
  taskId: string,
  path: string,
  _options: GzipInspectOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<GzipInspectReport> {
  return simulateTask(taskId, 420_000, MOCK_TOTAL_LINES, 4, onProgress, () => ({
    filePath: path,
    compressedBytes: 420_000,
    uncompressedBytes: MOCK_BYTE_SIZE,
    compressedSha256: mockSha256(`${path}:gzip`),
    uncompressedSha256: mockSha256(`${path}:raw`),
    lineCount: MOCK_TOTAL_LINES,
    invalidUtf8Lines: 0,
    formatMismatchLines: 0,
    expectedColumns: 5,
    issues: [],
    healthy: true,
    elapsedMs: 860,
  }))
}

export function mockInspectJsonl(
  taskId: string,
  path: string,
  _maxIssues = 50,
  onProgress?: (progress: TaskProgress) => void,
): Promise<JsonlInspectReport> {
  return simulateTask(taskId, 980_000, 5000, 4, onProgress, () => ({
    filePath: path,
    byteSize: 980_000,
    totalLines: 5000,
    validObjects: 5000,
    invalidLines: 0,
    keys: [
      { key: 'id', presentCount: 5000, nullCount: 0, dominantType: 'number' },
      { key: 'name', presentCount: 5000, nullCount: 0, dominantType: 'string' },
      { key: 'amount', presentCount: 4980, nullCount: 20, dominantType: 'number' },
    ],
    issues: [],
    healthy: true,
    elapsedMs: 520,
  }))
}

export async function mockInferSchema(
  path: string,
  delimiter = ',',
  csvQuoted = true,
): Promise<OttokSchemaContract> {
  const baseName = fileNameOf(path).replace(/\.[^.]+$/, '') || 'sample'
  return {
    ...mockSchemaContract(baseName.replace(/[^A-Za-z0-9_]+/g, '_'), delimiter),
    csvQuoted,
  }
}

export async function mockValidateSchema(
  taskId: string,
  path: string,
  contract: OttokSchemaContract,
  onProgress?: (progress: TaskProgress) => void,
): Promise<SchemaValidateReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => {
    const trailerEnabled = Boolean(contract.trailer?.enabled)
    return {
      schemaName: contract.name,
      extractedTrailerCount: trailerEnabled ? MOCK_TOTAL_LINES - 2 : null,
      extractedTrailerAmount: trailerEnabled ? '7499800.00' : null,
      rulesReport: {
        fileName: fileNameOf(path),
        dataRecords: MOCK_TOTAL_LINES - 2,
        violationCount: 0,
        amountSum: '7499800.00',
        recordCountMatched: trailerEnabled ? true : null,
        amountSumMatched: trailerEnabled ? true : null,
        passed: true,
        elapsedMs: 610,
        issues: [],
      },
    }
  })
}

export function mockProfileFile(
  taskId: string,
  path: string,
  options: ProfileOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<FileProfileReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => {
    const topValues = (values: string[]) =>
      values.slice(0, Math.max(1, Math.min(20, options.topK))).map((value, index) => ({
        value,
        count: 30_000 - index * 4_000,
      }))
    return {
      filePath: path,
      totalRows: MOCK_TOTAL_LINES - 1,
      columnCount: 5,
      columns: [
        {
          columnIndex: 0,
          name: 'id',
          nonEmptyCount: 119_999,
          emptyCount: 0,
          emptyRate: 0,
          minByteLen: 1,
          maxByteLen: 6,
          numericCount: 119_999,
          numericMin: '1',
          numericMax: '119999',
          numericSum: '7199940000',
          distinctCapped: true,
          topValues: topValues(['1', '2', '3', '4', '5']),
        },
        {
          columnIndex: 1,
          name: 'name',
          nonEmptyCount: 119_999,
          emptyCount: 0,
          emptyRate: 0,
          minByteLen: 6,
          maxByteLen: 12,
          numericCount: 0,
          numericMin: null,
          numericMax: null,
          numericSum: null,
          distinctCapped: true,
          topValues: topValues(['user-1', 'user-2', 'user-3', 'user-4', 'user-5']),
        },
        {
          columnIndex: 2,
          name: 'phone',
          nonEmptyCount: 119_999,
          emptyCount: 0,
          emptyRate: 0,
          minByteLen: 11,
          maxByteLen: 11,
          numericCount: 119_999,
          numericMin: '13800000000',
          numericMax: '13800009999',
          numericSum: '16559940000000',
          distinctCapped: true,
          topValues: topValues(['13800000001', '13800000002']),
        },
        {
          columnIndex: 3,
          name: 'amount',
          nonEmptyCount: 119_999,
          emptyCount: 0,
          emptyRate: 0,
          minByteLen: 4,
          maxByteLen: 12,
          numericCount: 119_999,
          numericMin: '1.25',
          numericMax: '149998.75',
          numericSum: '8999925000.00',
          distinctCapped: true,
          topValues: topValues(['1.25', '2.50', '3.75']),
        },
        {
          columnIndex: 4,
          name: 'city',
          nonEmptyCount: 119_996,
          emptyCount: 3,
          emptyRate: 0,
          minByteLen: 6,
          maxByteLen: 6,
          numericCount: 0,
          numericMin: null,
          numericMax: null,
          numericSum: null,
          distinctCapped: false,
          topValues: topValues(['北京', '上海', '深圳']),
        },
      ],
      elapsedMs: 720,
    }
  })
}

export function mockInspectDirectory(
  taskId: string,
  dir: string,
  onProgress?: (progress: TaskProgress) => void,
): Promise<DirectoryInspectReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE * 2, MOCK_TOTAL_LINES * 2, 5, onProgress, () => ({
    directory: dir,
    totalFiles: 2,
    healthyFiles: 2,
    unhealthyFiles: 0,
    totalBytes: MOCK_BYTE_SIZE * 2,
    totalLines: MOCK_TOTAL_LINES * 2,
    items: [
      {
        fileName: 'orders-2026-12.csv',
        filePath: `${dir}/orders-2026-12.csv`,
        byteSize: MOCK_BYTE_SIZE,
        lineCount: MOCK_TOTAL_LINES,
        invalidUtf8Lines: 0,
        formatMismatchLines: 0,
        hasUtf8Bom: false,
        lineEnding: 'LF',
        healthy: true,
        sha256: mockSha256(`${dir}/orders-2026-12.csv`),
      },
      {
        fileName: 'customers-2026-12.csv',
        filePath: `${dir}/customers-2026-12.csv`,
        byteSize: MOCK_BYTE_SIZE,
        lineCount: MOCK_TOTAL_LINES,
        invalidUtf8Lines: 0,
        formatMismatchLines: 0,
        hasUtf8Bom: false,
        lineEnding: 'LF',
        healthy: true,
        sha256: mockSha256(`${dir}/customers-2026-12.csv`),
      },
    ],
    elapsedMs: 1080,
  }))
}

export function mockValidateRules(
  taskId: string,
  path: string,
  options: RulesValidateOptions,
  onProgress?: (progress: TaskProgress) => void,
): Promise<RulesValidateReport> {
  return simulateTask(taskId, MOCK_BYTE_SIZE, MOCK_TOTAL_LINES, 4, onProgress, () => {
    const dataRecords = MOCK_TOTAL_LINES - 2
    const amountSum = '7499800.00'
    const recordCountMatched =
      options.expectedRecordCount == null ? null : options.expectedRecordCount === dataRecords
    const amountSumMatched =
      options.expectedAmountSum == null ? null : options.expectedAmountSum === amountSum
    const passed = recordCountMatched !== false && amountSumMatched !== false
    return {
      fileName: fileNameOf(path),
      dataRecords,
      violationCount: passed ? 0 : 1,
      amountSum,
      recordCountMatched,
      amountSumMatched,
      passed,
      elapsedMs: 480,
      issues: passed
        ? []
        : [{ lineNumber: dataRecords, kind: 'SUMMARY_MISMATCH', detail: '模拟汇总核对差异' }],
    }
  })
}
