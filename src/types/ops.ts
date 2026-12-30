import type { LineIssue } from './toolkit'

export type OverflowPolicy = 'TRUNCATE' | 'MERGE_LAST'

export interface DelimitedAlignOptions {
  delimiter: string
  expectedColumns: number
  csvQuoted?: boolean
  keepHeader?: boolean
  padValue?: string
  overflowPolicy?: OverflowPolicy
}

export interface DelimitedAlignReport {
  sourcePath: string
  outputPath: string
  totalLines: number
  unchangedLines: number
  paddedLines: number
  overflowFixedLines: number
  invalidUtf8Lines: number
  elapsedMs: number
}

export type ByteWidthEncoding = 'UTF8' | 'GBK'
export type FixedAlignSide = 'LEFT' | 'RIGHT'

export interface FixedFieldSpec {
  name: string
  width: number
  align: FixedAlignSide
  padChar: string
}

export interface FixedWidthOptions {
  fields: FixedFieldSpec[]
  encoding?: ByteWidthEncoding
  truncateOverflow?: boolean
  maxIssues?: number
}

export interface FixedWidthReport {
  sourcePath: string
  outputPath: string | null
  expectedLineBytes: number
  totalLines: number
  validLines: number
  shortLines: number
  longLines: number
  fixedLines: number
  issues: LineIssue[]
  elapsedMs: number
}

export type FixedConvertDirection = 'FIXED_TO_DELIMITED' | 'DELIMITED_TO_FIXED'

export interface FixedConvertOptions {
  direction: FixedConvertDirection
  fields: FixedFieldSpec[]
  delimiter: string
  encoding?: ByteWidthEncoding
  csvQuoted?: boolean
  hasHeader?: boolean
  trimPadding?: boolean
}

export interface FixedConvertReport {
  sourcePath: string
  outputPath: string
  processedLines: number
  truncatedFields: number
  elapsedMs: number
}

export interface ColumnSplitOptions {
  delimiter: string
  columnIndex: number
  csvQuoted?: boolean
  hasHeader?: boolean
  filePrefix?: string
  maxOpenFiles?: number
}

export interface ColumnSplitGroup {
  key: string
  path: string
  lines: number
}

export interface ColumnSplitReport {
  sourcePath: string
  outputDir: string
  totalDataLines: number
  groupCount: number
  groups: ColumnSplitGroup[]
  elapsedMs: number
}

export type LogLevel = 'ERROR' | 'WARN' | 'INFO' | 'DEBUG' | 'OTHER'

export interface LogAnalyzeOptions {
  topN?: number
  maxBuckets?: number
}

export interface LogMinuteBucket {
  minute: string
  totalEvents: number
  errorCount: number
  warnCount: number
  infoCount: number
  firstErrorLine: number | null
  firstErrorOffset: number | null
}

export interface LogErrorCluster {
  fingerprint: string
  count: number
  firstSeen: string
  lastSeen: string
  sampleLine: number
  sampleOffset: number
  sampleSnippet: string
}

export interface LogAnalyzeReport {
  path: string
  fileSizeBytes: number
  totalLines: number
  totalEvents: number
  errorEvents: number
  warnEvents: number
  infoEvents: number
  debugEvents: number
  multilineEvents: number
  firstTimestamp: string | null
  lastTimestamp: string | null
  minuteBuckets: LogMinuteBucket[]
  topErrors: LogErrorCluster[]
  elapsedMs: number
}

export interface LogTimeSliceOptions {
  startTime: string
  endTime: string
  forceLinear?: boolean
}

export interface LogTimeSliceReport {
  sourcePath: string
  outputPath: string
  usedBinarySearch: boolean
  startByteOffset: number
  endByteOffset: number
  matchedLines: number
  outputBytes: number
  elapsedMs: number
}

export interface LogTraceExtractOptions {
  keywords: string[]
  ignoreCase?: boolean
  levels?: LogLevel[]
  maxEvents?: number
}

export interface LogTraceExtractReport {
  sourcePath: string
  outputPath: string
  scannedLines: number
  matchedEvents: number
  writtenLines: number
  elapsedMs: number
}

export type RenameCaseMode = 'KEEP' | 'LOWER' | 'UPPER'

export interface BatchRenameOptions {
  extensions?: string[]
  recursive?: boolean
  find?: string
  replace?: string
  useRegex?: boolean
  template?: string
  prefix?: string
  suffix?: string
  caseMode?: RenameCaseMode
  seqStart?: number
  dateLabel?: string
}

export interface RenamePlanItem {
  oldPath: string
  newPath: string
  oldName: string
  newName: string
  changed: boolean
  conflict: string | null
}

export interface BatchRenamePreviewReport {
  directory: string
  totalFiles: number
  changedFiles: number
  conflictCount: number
  items: RenamePlanItem[]
}

export interface RenameJournalEntry {
  fromPath: string
  toPath: string
}

export interface BatchRenameExecuteReport {
  renamedCount: number
  skippedCount: number
  journal: RenameJournalEntry[]
}

export interface JsonToCsvOptions {
  delimiter?: string
  columns?: string[]
  inferRows?: number
  flattenNested?: boolean
  writeHeader?: boolean
}

export interface JsonToCsvReport {
  sourcePath: string
  outputPath: string
  detectedFormat: string
  columns: string[]
  writtenRows: number
  skippedLines: number
  elapsedMs: number
}

export interface CsvToJsonOptions {
  delimiter?: string
  csvQuoted?: boolean
  hasHeader?: boolean
  outputArray?: boolean
  inferTypes?: boolean
}

export interface CsvToJsonReport {
  sourcePath: string
  outputPath: string
  outputFormat: string
  writtenRecords: number
  elapsedMs: number
}

export type BinFixedDirection = 'BIN_TO_DELIMITED' | 'DELIMITED_TO_BIN'

export interface BinFixedConvertOptions {
  direction: BinFixedDirection
  fields: FixedFieldSpec[]
  delimiter?: string
  encoding?: ByteWidthEncoding
  csvQuoted?: boolean
  hasHeader?: boolean
  trimPadding?: boolean
}

export interface BinFixedConvertReport {
  sourcePath: string
  outputPath: string
  recordByteWidth: number
  processedRecords: number
  trailingPartialBytes: number
  truncatedFields: number
  elapsedMs: number
}

export interface HexDumpRow {
  offset: number
  offsetHex: string
  hexBytes: string
  asciiPreview: string
}

export interface HexDumpReport {
  path: string
  fileSizeBytes: number
  startOffset: number
  bytesRead: number
  magicHint: string
  rows: HexDumpRow[]
}

export interface DiagnosticSummary {
  appVersion: string
  os: string
  arch: string
  cpuCores: number
  logDir: string
  logFile: string
  logSizeBytes: number
  recentTaskCount: number
  summaryText: string
}

export interface AppUpdateCheckResult {
  currentVersion: string
  latestVersion: string
  hasUpdate: boolean
  releaseUrl: string
  notes: string
}

export interface LocalDataCleanupReport {
  dataDir: string
  logDir: string
  removedFiles: string[]
  cliUninstalled: boolean
  platform: string
  message: string
}

export type McpHost = 'claude-code' | 'codex' | 'antigravity' | 'generic-json'
export type McpConfigScope = 'user' | 'project'
export type McpConfigFormat = 'json' | 'toml'
export type McpDataLevel = 'METADATA' | 'MASKED' | 'RAW'

export interface McpSetupRequest {
  host: McpHost
  scope: McpConfigScope
  projectDir: string | null
  allowDirs: string[]
  dataLevel: McpDataLevel
  serverName?: string | null
}

export interface McpHostStatus {
  host: McpHost
  displayName: string
  format: McpConfigFormat
  supportsProjectScope: boolean
  supportsAutoApply: boolean
  configPath: string
  configExists: boolean
  configured: boolean
  configuredCommand: string | null
  configuredArgs: string[]
  parseError: string | null
}

export interface McpSetupPreview {
  host: McpHost
  scope: McpConfigScope
  format: McpConfigFormat
  supportsAutoApply: boolean
  configPath: string
  command: string
  args: string[]
  snippet: string
  cliCommand: string | null
  alreadyConfigured: boolean
  warnings: string[]
}

export interface McpApplyResult {
  host: McpHost
  scope: McpConfigScope
  configPath: string
  backupPath: string | null
  applied: boolean
  removed: boolean
  message: string
  warnings: string[]
}

export interface McpDoctorCheck {
  id: string
  label: string
  ok: boolean
  detail: string
}

export interface McpDoctorReport {
  ok: boolean
  binaryPath: string
  protocolVersion: string | null
  toolCount: number
  expectedToolCount: number
  checks: McpDoctorCheck[]
  hostStatuses: McpHostStatus[]
}
