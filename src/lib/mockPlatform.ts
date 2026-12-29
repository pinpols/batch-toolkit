import { simulateTask } from '@/lib/mockIpc'
import { mockWriteTextFile } from '@/lib/mockM2'
import type {
  OttokSchemaContract,
  PlatformChannelSummary,
  PlatformErrorDownloadReport,
  PlatformFileTemplatePage,
  PlatformFileTemplateSummary,
  PlatformLoginResult,
  PlatformSessionStatus,
  PlatformTenantSummary,
  PlatformUploadReport,
  PlatformUploadRequest,
  PlatformUploadTarget,
  TaskProgress,
} from '@/types/toolkit'

const DISCONNECTED: PlatformSessionStatus = {
  connected: false,
  baseUrl: null,
  username: null,
  tenantId: null,
  authorities: [],
}

const TENANTS: PlatformTenantSummary[] = [
  { tenantId: 'ta', tenantName: '华东业务租户', status: 'ACTIVE' },
  { tenantId: 'tb', tenantName: '华南业务租户', status: 'ACTIVE' },
]

const CHANNELS: PlatformChannelSummary[] = [
  { id: 1, channelCode: 'SFTP_INBOUND_01', channelName: 'SFTP 主通道' },
  { id: 2, channelCode: 'SFTP_BACKUP_02', channelName: 'SFTP 备通道' },
]

const UPLOAD_TARGETS: PlatformUploadTarget[] = [
  {
    tenantId: 'ta',
    calendarCode: 'DAILY',
    workflowDefinitionId: 101,
    workflowCode: 'WF_DAILY_IMPORT',
    workflowName: '日终入库跑批',
    fileGroupCode: 'INBOUND_ORDERS',
  },
]

const TEMPLATE_CATALOG: PlatformFileTemplateSummary[] = Array.from({ length: 18 }, (_, index) => {
  const seq = String(index + 1).padStart(2, '0')
  return {
    id: 1000 + index + 1,
    tenantId: index % 2 === 0 ? 'ta' : 'tb',
    templateCode: `ORDERS_TPL_${seq}`,
    templateName: `订单入库模板 ${seq}`,
    fileFormatType: 'DELIMITED',
    delimiter: index % 3 === 0 ? '\t' : ',',
    charset: index % 4 === 0 ? 'GB18030' : 'UTF-8',
    headerRows: 1,
    fieldMappings: null,
    description: index % 2 === 0 ? '浏览器模拟 IPC 契约模板' : '备选业务模板',
  }
})

let session: PlatformSessionStatus = { ...DISCONNECTED }
let pendingMfa: { challengeId: string; username: string; baseUrl: string } | null = null
// 浏览器模拟钥匙串仅在内存中保存，绝不写入 localStorage 或日志
const savedPasswordMemory = new Map<string, string>()

function credentialKey(baseUrl: string, username: string): string {
  return `${baseUrl.trim()}|${username.trim()}`
}

function authoritiesFor(username: string): string[] {
  const lower = username.toLowerCase()
  if (lower.includes('admin') && !lower.includes('tenant')) return ['ROLE_ADMIN']
  if (lower.includes('auditor')) return ['ROLE_AUDITOR']
  if (lower.includes('tenant')) return ['ROLE_TENANT_ADMIN']
  return ['ROLE_TENANT_USER']
}

function buildSession(baseUrl: string, username: string): PlatformSessionStatus {
  const authorities = authoritiesFor(username)
  const isAdmin = authorities.includes('ROLE_ADMIN')
  return {
    connected: true,
    baseUrl,
    username,
    tenantId: isAdmin ? 'system' : 'ta',
    authorities,
  }
}

export async function mockPlatformLogin(
  baseUrl: string,
  username: string,
  password: string,
): Promise<PlatformLoginResult> {
  if (!baseUrl.trim() || !username.trim() || !password) {
    throw new Error('请完整填写平台地址、账号与密码')
  }
  if (username.toLowerCase().includes('mfa')) {
    pendingMfa = {
      challengeId: `mock-challenge-${Date.now()}`,
      username,
      baseUrl: baseUrl.trim(),
    }
    return {
      authStatus: 'MFA_REQUIRED',
      session: null,
      challengeId: pendingMfa.challengeId,
      username,
      tenantId: null,
      mustChangePassword: false,
    }
  }
  session = buildSession(baseUrl.trim(), username.trim())
  pendingMfa = null
  return {
    authStatus: 'LOGIN_SUCCESS',
    session,
    challengeId: null,
    username: session.username,
    tenantId: session.tenantId,
    mustChangePassword: false,
  }
}

export async function mockPlatformVerifyMfa(
  challengeId: string,
  code: string,
): Promise<PlatformLoginResult> {
  if (!pendingMfa || pendingMfa.challengeId !== challengeId) {
    throw new Error('二步验证会话已失效，请重新登录')
  }
  if (code.trim().length < 6 || code.trim().length > 32) {
    throw new Error('请输入 6 位动态验证码或一次性恢复码')
  }
  session = buildSession(pendingMfa.baseUrl, pendingMfa.username)
  pendingMfa = null
  return {
    authStatus: 'LOGIN_SUCCESS',
    session,
    challengeId: null,
    username: session.username,
    tenantId: session.tenantId,
    mustChangePassword: false,
  }
}

export function mockPlatformCancelMfa(): void {
  pendingMfa = null
}

export async function mockPlatformLogout(): Promise<PlatformSessionStatus> {
  session = { ...DISCONNECTED }
  pendingMfa = null
  return { ...session }
}

export function mockPlatformSessionStatus(): PlatformSessionStatus {
  return { ...session, authorities: [...session.authorities] }
}

export async function mockPlatformListTenants(): Promise<PlatformTenantSummary[]> {
  if (!session.connected) throw new Error('请先连接 OtterFlow 平台')
  return TENANTS.map((tenant) => ({ ...tenant }))
}

export function mockPlatformSwitchTenant(tenantId: string): PlatformSessionStatus {
  if (!session.connected) throw new Error('请先连接 OtterFlow 平台')
  session = { ...session, tenantId }
  return { ...session, authorities: [...session.authorities] }
}

export async function mockPlatformListTemplates(
  keyword?: string,
  pageNo = 1,
  pageSize = 15,
): Promise<PlatformFileTemplatePage> {
  if (!session.connected) throw new Error('请先连接 OtterFlow 平台')
  const needle = (keyword ?? '').trim().toLowerCase()
  const filtered = TEMPLATE_CATALOG.filter((tpl) => {
    if (session.tenantId && session.tenantId !== 'system' && tpl.tenantId !== session.tenantId) {
      return false
    }
    if (!needle) return true
    return (
      tpl.templateCode.toLowerCase().includes(needle) ||
      tpl.templateName.toLowerCase().includes(needle)
    )
  })
  const safePageSize = Math.max(1, pageSize)
  const safePageNo = Math.max(1, pageNo)
  const start = (safePageNo - 1) * safePageSize
  const items = filtered.slice(start, start + safePageSize).map((tpl) => ({ ...tpl }))
  return {
    items,
    total: filtered.length,
    pageNo: safePageNo,
    pageSize: safePageSize,
    hasMore: start + items.length < filtered.length,
  }
}

export function mockPlatformTemplateToSchema(
  template: PlatformFileTemplateSummary,
): OttokSchemaContract {
  return {
    schemaVersion: 'ottok-schema-v1',
    name: template.templateCode,
    description: template.description ?? template.templateName,
    delimiter: template.delimiter || ',',
    csvQuoted: true,
    hasHeader: template.headerRows > 0,
    amountColumn: 3,
    trailer: null,
    columnRules: [
      {
        columnIndex: 0,
        name: 'id',
        required: true,
        minLen: 1,
        maxLen: 16,
        numericOnly: true,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 1,
        name: 'name',
        required: true,
        minLen: 1,
        maxLen: 64,
        numericOnly: false,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 2,
        name: 'phone',
        required: false,
        minLen: null,
        maxLen: 20,
        numericOnly: false,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 3,
        name: 'amount',
        required: true,
        minLen: null,
        maxLen: null,
        numericOnly: true,
        isoDate: false,
        allowedValues: [],
      },
    ],
  }
}

export async function mockPlatformListUploadTargets(): Promise<
  [PlatformUploadTarget[], PlatformChannelSummary[]]
> {
  if (!session.connected) throw new Error('请先连接 OtterFlow 平台')
  return [
    UPLOAD_TARGETS.map((target) => ({ ...target, tenantId: session.tenantId ?? target.tenantId })),
    CHANNELS.map((channel) => ({ ...channel })),
  ]
}

export function mockPlatformUploadChunked(
  taskId: string,
  request: PlatformUploadRequest,
  onProgress?: (progress: TaskProgress) => void,
): Promise<PlatformUploadReport> {
  if (!session.connected) return Promise.reject(new Error('请先连接 OtterFlow 平台'))
  const fileName = request.filePath.split(/[\\/]/).filter(Boolean).pop() || request.filePath
  const totalBytes = 4 * 1024 * 1024
  const totalChunks = 4
  const skippedChunks = request.resumeFileId ? 1 : 0
  return simulateTask(taskId, totalBytes, 120_000, totalChunks, onProgress, () => ({
    fileId: request.resumeFileId ?? 2001,
    fileName,
    totalBytes,
    totalChunks,
    skippedChunks,
    confirmedArrival: request.confirmArrival,
    elapsedMs: 420,
  }))
}

export async function mockPlatformDownloadErrors(
  fileId: number,
  savePath: string,
): Promise<PlatformErrorDownloadReport> {
  if (!session.connected) throw new Error('请先连接 OtterFlow 平台')
  const content = [
    'lineNumber,errorCode,errorMessage',
    `3,COLUMN_COUNT_MISMATCH,文件 ${fileId} 第 3 行列数不足`,
    `9,AMOUNT_FORMAT,文件 ${fileId} 第 9 行金额非法`,
  ].join('\n')
  mockWriteTextFile(savePath, content)
  const bytesWritten = new TextEncoder().encode(content).length
  return { fileId, savedPath: savePath, bytesWritten }
}

export function mockPlatformLoadSavedPassword(baseUrl: string, username: string): string | null {
  return savedPasswordMemory.get(credentialKey(baseUrl, username)) ?? null
}

export async function mockPlatformSavePassword(
  baseUrl: string,
  username: string,
  password: string,
): Promise<void> {
  savedPasswordMemory.set(credentialKey(baseUrl, username), password)
}

export async function mockPlatformDeleteSavedPassword(
  baseUrl: string,
  username: string,
): Promise<void> {
  savedPasswordMemory.delete(credentialKey(baseUrl, username))
}
