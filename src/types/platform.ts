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

export interface PlatformSessionStatus {
  connected: boolean
  baseUrl: string | null
  username: string | null
  tenantId: string | null
  authorities: string[]
}

export interface PlatformLoginResult {
  authStatus: string
  session: PlatformSessionStatus | null
  challengeId: string | null
  username: string | null
  tenantId: string | null
  mustChangePassword: boolean
}

export interface PlatformTenantSummary {
  tenantId: string
  tenantName: string
  status: string
}

export interface PlatformFileTemplateSummary {
  id: number
  tenantId: string
  templateCode: string
  templateName: string
  fileFormatType: string
  delimiter: string
  charset: string
  headerRows: number
  fieldMappings: string | null
  description: string | null
}

export interface PlatformFileTemplatePage {
  items: PlatformFileTemplateSummary[]
  total: number
  pageNo: number
  pageSize: number
  hasMore: boolean
}

export interface PlatformUploadTarget {
  tenantId: string
  calendarCode: string
  workflowDefinitionId: number
  workflowCode: string
  workflowName: string
  fileGroupCode: string
}

export interface PlatformChannelSummary {
  id: number
  channelCode: string
  channelName: string
}

export interface PlatformUploadRequest {
  filePath: string
  channelCode: string
  confirmArrival: boolean
  resumeFileId: number | null
}

export interface PlatformUploadReport {
  fileId: number
  fileName: string
  totalBytes: number
  totalChunks: number
  skippedChunks: number
  confirmedArrival: boolean
  elapsedMs: number
}

export interface PlatformErrorDownloadReport {
  fileId: number
  savedPath: string
  bytesWritten: number
}

export interface DeepLinkPayload {
  action: 'open' | 'upload' | 'errors' | 'template'
  server: string | null
  channelCode: string | null
  fileId: number | null
  templateCode: string | null
}
