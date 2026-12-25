export type LineEndingStyle = 'LF' | 'CRLF' | 'MIXED' | 'NONE'
export type TargetLineEnding = 'LF' | 'CRLF'
export type FileArrivalIntegrityStatus = 'VERIFIED' | 'MISSING_CHK' | 'INTEGRITY_FAILED'
export type DiffKind = 'LEFT_ONLY' | 'RIGHT_ONLY' | 'VALUE_MISMATCH'
export type MaskStrategy =
  'PHONE' | 'ID_CARD' | 'BANK_CARD' | 'NAME' | 'EMAIL' | 'HASH_SHA256' | 'REDACT'
export type MockFormat = 'CSV' | 'FIXED_WIDTH'

export type SourceEncoding =
  'AUTO' | 'UTF8' | 'GB18030' | 'GBK' | 'UTF16_LE' | 'UTF16_BE' | 'WINDOWS1252'

export type WorkbenchModule =
  'inspect' | 'sidecar' | 'explore' | 'transform' | 'reconcile' | 'maskMock' | 'recipe'

export interface TaskProgress {
  bytesProcessed: number
  totalBytes: number
  linesProcessed: number
  throughputMbS: number
  done: boolean
}

export interface FileSniffResult {
  fileName: string
  byteSize: number
  isChkFile: boolean
  pairedChkPath: string | null
  pairedDataPath: string | null
  hasUtf8Bom: boolean
  lineEnding: LineEndingStyle
  suggestedDelimiter: string | null
  suggestedFixedByteWidth: number | null
  estimatedColumns: number | null
  sampleLines: number
}

export interface LineIssue {
  lineNumber: number
  kind: string
  detail: string
}

export interface FileInspectOptions {
  delimiter: string | null
  csvQuoted: boolean
  fixedByteWidth: number | null
  maxIssues: number | null
  skipHeaderLines: number
  skipFooterLines: number
}

export interface FileInspectReport {
  fileName: string
  byteSize: number
  lineCount: number
  blankLines: number
  sha256: string
  hasUtf8Bom: boolean
  lineEnding: LineEndingStyle
  invalidUtf8Lines: number
  formatMismatchLines: number
  expectedColumns: number | null
  elapsedMs: number
  throughputMbS: number
  issues: LineIssue[]
  healthy: boolean
}

export interface ColumnSchemaRule {
  columnIndex: number
  name: string
  required: boolean
  minLen: number | null
  maxLen: number | null
  numericOnly: boolean
  isoDate: boolean
  allowedValues: string[]
}

export interface RulesValidateOptions {
  delimiter: string
  csvQuoted: boolean
  hasHeader: boolean
  amountColumn: number | null
  expectedRecordCount: number | null
  expectedAmountSum: string | null
  columnRules: ColumnSchemaRule[]
  maxIssues: number | null
}

export interface RulesValidateReport {
  fileName: string
  dataRecords: number
  violationCount: number
  amountSum: string | null
  recordCountMatched: boolean | null
  amountSumMatched: boolean | null
  passed: boolean
  elapsedMs: number
  issues: LineIssue[]
}

export interface ChkGenerateOptions {
  outputPath?: string | null
  schemaVersion?: string | null
  bizDate?: string | null
  batchNo?: string | null
  recordCount?: number | null
  tenantId?: string | null
  fileGroupCode?: string | null
  generatedAt?: string | null
}

export interface ChkManifest {
  schemaVersion: string
  fileName: string
  sizeBytes: number
  checksumType: string
  checksumValue: string
  checksumScope: string
  bizDate?: string | null
  batchNo?: string | null
  recordCount?: number | null
  tenantId?: string | null
  fileGroupCode?: string | null
  generatedAt?: string | null
}

export interface ChkVerifyResult {
  valid: boolean
  chkPath: string
  expected: ChkManifest
  actual: ChkManifest
  mismatches: string[]
}

export interface DirectoryChkItem {
  fileName: string
  filePath: string
  chkPath: string
  status: FileArrivalIntegrityStatus
  sizeBytes: number | null
  detail: string
}

export interface DirectoryChkVerifyReport {
  directory: string
  totalFiles: number
  verifiedCount: number
  missingChkCount: number
  failedCount: number
  allVerified: boolean
  items: DirectoryChkItem[]
}

export interface FilePreview {
  fileName: string
  startLine: number
  lines: string[]
  hasMore: boolean
}

export interface FileSearchOptions {
  query: string
  caseSensitive: boolean
  columnIndex: number | null
  delimiter: string | null
  csvQuoted: boolean
  maxMatches: number | null
  exportPath: string | null
}

export interface SearchMatch {
  lineNumber: number
  byteOffset: number
  preview: string
}

export interface FileSearchReport {
  fileName: string
  scannedLines: number
  totalMatches: number
  elapsedMs: number
  exportedPath: string | null
  matches: SearchMatch[]
}

export interface CleanFileReport {
  cleanPath: string
  badPath: string
  totalLines: number
  cleanLines: number
  badLines: number
  elapsedMs: number
}

export interface NormalizeOptions {
  outputPath: string
  targetLineEnding: TargetLineEnding
  stripUtf8Bom: boolean
}

export interface NormalizeReport {
  outputPath: string
  totalLines: number
  bytesWritten: number
  strippedBom: boolean
  elapsedMs: number
}

export interface SplitOptions {
  outputDir: string
  maxLines: number | null
  maxBytes: number | null
  preserveHeader: boolean
  generateChk: boolean
}

export interface SplitShardInfo {
  path: string
  chkPath: string | null
  lineCount: number
  byteSize: number
}

export interface SplitReport {
  sourceFile: string
  totalLines: number
  shardCount: number
  shards: SplitShardInfo[]
  elapsedMs: number
}

export interface MergeOptions {
  inputPaths: string[]
  outputPath: string
  skipSubsequentHeaders: boolean
  generateChk: boolean
}

export interface MergeReport {
  outputPath: string
  chkPath: string | null
  inputCount: number
  totalLines: number
  totalBytes: number
  elapsedMs: number
}

export interface ReconcileOptions {
  delimiter: string | null
  csvQuoted: boolean
  keyColumn: number | null
  keyColumns?: number[]
  ignoreColumns?: number[]
  amountColumn?: number | null
  amountTolerance?: string | null
  skipHeader: boolean
  maxDiffs: number | null
  maxKeys: number | null
  exportDiffPath: string | null
}

export interface ReconcileDiffItem {
  kind: DiffKind
  key: string
  leftLine: number | null
  rightLine: number | null
  detail: string
}

export interface ReconcileReport {
  leftFile: string
  rightFile: string
  leftRecords: number
  rightRecords: number
  matchedCount: number
  leftOnlyCount: number
  rightOnlyCount: number
  mismatchCount: number
  identical: boolean
  keyLimitReached: boolean
  elapsedMs: number
  exportedPath: string | null
  diffs: ReconcileDiffItem[]
}

export interface ColumnMaskRule {
  columnIndex: number
  strategy: MaskStrategy
}

export interface MaskOptions {
  outputPath: string
  delimiter: string
  csvQuoted: boolean
  hasHeader: boolean
  rules: ColumnMaskRule[]
  generateChk: boolean
}

export interface MaskReport {
  outputPath: string
  chkPath: string | null
  totalLines: number
  maskedCells: number
  elapsedMs: number
}

export interface MockGenerateOptions {
  outputPath: string
  format: MockFormat
  rowCount: number
  delimiter: string
  badRowEvery: number
  generateChk: boolean
}

export interface MockGenerateReport {
  outputPath: string
  chkPath: string | null
  totalLines: number
  injectedBadLines: number
  byteSize: number
  elapsedMs: number
}

export interface EncodingDetectResult {
  detected: string
  hasBom: boolean
  confidence: string
}

export interface TranscodeOptions {
  outputPath: string
  sourceEncoding: SourceEncoding
  targetLineEnding: TargetLineEnding | null
  stripUtf8Bom: boolean
  generateChk: boolean
}

export interface TranscodeReport {
  inputPath: string
  outputPath: string
  detectedEncoding: string
  bytesRead: number
  bytesWritten: number
  hadMalformedSequences: boolean
  outputSha256: string
  chkPath: string | null
  elapsedMs: number
}

export interface GzipInspectOptions {
  delimiter: string | null
  csvQuoted: boolean
  maxIssues: number
}

export interface GzipInspectReport {
  filePath: string
  compressedBytes: number
  uncompressedBytes: number
  compressedSha256: string
  uncompressedSha256: string
  lineCount: number
  invalidUtf8Lines: number
  formatMismatchLines: number
  expectedColumns: number | null
  issues: LineIssue[]
  healthy: boolean
  elapsedMs: number
}

export interface GzipTransformReport {
  inputPath: string
  outputPath: string
  inputBytes: number
  outputBytes: number
  outputSha256: string
  chkPath: string | null
  elapsedMs: number
}

export interface JsonlKeyStat {
  key: string
  presentCount: number
  nullCount: number
  dominantType: string
}

export interface JsonlIssue {
  lineNumber: number
  detail: string
}

export interface JsonlInspectReport {
  filePath: string
  byteSize: number
  totalLines: number
  validObjects: number
  invalidLines: number
  keys: JsonlKeyStat[]
  issues: JsonlIssue[]
  healthy: boolean
  elapsedMs: number
}

export interface TrailerSpec {
  enabled: boolean
  delimiter: string | null
  countColumn: number | null
  amountColumn: number | null
}

export interface OttokSchemaContract {
  schemaVersion: string
  name: string
  description?: string | null
  delimiter: string
  csvQuoted: boolean
  hasHeader: boolean
  amountColumn: number | null
  trailer?: TrailerSpec | null
  columnRules: ColumnSchemaRule[]
}

export interface SchemaValidateReport {
  schemaName: string
  extractedTrailerCount: number | null
  extractedTrailerAmount: string | null
  rulesReport: RulesValidateReport
}

export interface ProfileOptions {
  delimiter: string
  csvQuoted: boolean
  hasHeader: boolean
  topK: number
}

export interface ValueFrequency {
  value: string
  count: number
}

export interface ColumnProfile {
  columnIndex: number
  name: string
  nonEmptyCount: number
  emptyCount: number
  emptyRate: number
  minByteLen: number
  maxByteLen: number
  numericCount: number
  numericMin: string | null
  numericMax: string | null
  numericSum: string | null
  distinctCapped: boolean
  topValues: ValueFrequency[]
}

export interface FileProfileReport {
  filePath: string
  totalRows: number
  columnCount: number
  columns: ColumnProfile[]
  elapsedMs: number
}

export interface DirectoryInspectItem {
  fileName: string
  filePath: string
  byteSize: number
  lineCount: number
  invalidUtf8Lines: number
  formatMismatchLines: number
  hasUtf8Bom: boolean
  lineEnding: string
  healthy: boolean
  sha256: string
}

export interface DirectoryInspectReport {
  directory: string
  totalFiles: number
  healthyFiles: number
  unhealthyFiles: number
  totalBytes: number
  totalLines: number
  items: DirectoryInspectItem[]
  elapsedMs: number
}

export type RecipeStep =
  | {
      kind: 'TRANSCODE'
      source_encoding: SourceEncoding
      target_line_ending: TargetLineEnding | null
      strip_utf8_bom: boolean
    }
  | {
      kind: 'NORMALIZE'
      target_line_ending: TargetLineEnding
      strip_utf8_bom: boolean
    }
  | {
      kind: 'CLEAN'
      delimiter: string | null
      csv_quoted: boolean
    }
  | {
      kind: 'MASK'
      delimiter: string
      has_header: boolean
      rules: ColumnMaskRule[]
    }
  | {
      kind: 'SPLIT'
      max_lines: number
      preserve_header: boolean
      generate_chk: boolean
    }
  | {
      kind: 'COMPRESS_GZIP'
      generate_chk: boolean
    }
  | {
      kind: 'GENERATE_CHK'
      schema_version: string | null
      biz_date: string | null
      batch_no: string | null
      file_group_code: string | null
      tenant_id: string | null
    }

export interface OttokRecipe {
  recipeVersion: string
  name: string
  description?: string | null
  steps: RecipeStep[]
}

export interface RecipeStepResult {
  stepIndex: number
  stepName: string
  outputPath: string
  summary: string
  elapsedMs: number
}

export interface RecipeRunReport {
  recipeName: string
  inputPath: string
  finalOutputPath: string
  stepResults: RecipeStepResult[]
  elapsedMs: number
}

export interface CliInstallStatus {
  platform: string
  targetDir: string
  targetBin: string
  installed: boolean
  inPath: boolean
  sourceFound: boolean
}

export interface CliInstallResult {
  installed: boolean
  targetBin: string
  pathUpdated: boolean
  message: string
}

export interface TaskHistoryRecord {
  id: string
  timestampMs: number
  module: string
  label: string
  status: 'success' | 'error' | 'cancelled'
  inputPath: string | null
  outputPath: string | null
  durationMs: number
  summary: string
}

export interface InterruptedTask {
  taskId: string
  module: string
  label: string
  filePath: string | null
  startedAtMs: number
}
