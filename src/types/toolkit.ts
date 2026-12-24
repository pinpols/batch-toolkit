export interface LineIssue {
  lineNumber: number
  kind: string
  detail: string
}

export interface FileInspectOptions {
  delimiter: string | null
  fixedByteWidth: number | null
  maxIssues: number | null
}

export interface FileInspectReport {
  fileName: string
  byteSize: number
  lineCount: number
  sha256: string
  invalidUtf8Lines: number
  formatMismatchLines: number
  expectedColumns: number | null
  issues: LineIssue[]
  healthy: boolean
}

export interface ChkManifest {
  fileName: string
  byteSize: number
  lineCount: number
  sha256: string
}

export interface ChkVerifyResult {
  valid: boolean
  chkPath: string
  expected: ChkManifest
  actual: ChkManifest
  mismatches: string[]
}

export interface FilePreview {
  fileName: string
  startLine: number
  lines: string[]
  hasMore: boolean
}
