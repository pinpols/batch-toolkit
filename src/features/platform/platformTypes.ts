import type { TaskOutcome } from '@/stores/taskQueue'
import type {
  DeepLinkPayload,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
  TaskProgress,
} from '@/types/toolkit'

export const TEMPLATE_PAGE_SIZE = 15

export const EMPTY_TEMPLATE_PAGE = {
  items: [] as PlatformFileTemplateSummary[],
  total: 0,
  pageNo: 1,
  pageSize: TEMPLATE_PAGE_SIZE,
  hasMore: false,
}

export type PlatformTab = 'templates' | 'upload' | 'errors'

export interface PlatformFeedback {
  kind: 'info' | 'error'
  text: string
}

export interface PlatformLinkModalProps {
  open: boolean
  status: PlatformSessionStatus
  currentFilePath: string
  deepLink?: DeepLinkPayload | null
  onClose: () => void
  onStatusChange: (status: PlatformSessionStatus) => void
  onOpenLocalFile: (path: string) => void
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** 统一格式化平台账号展示标签，避免 tenantId 为空时出现 `username @ null` / `username@null`。 */
export function formatPlatformUserLabel(
  username: string | null | undefined,
  tenantId: string | null | undefined,
  spaced = false,
): string {
  const user = username?.trim() ?? ''
  const tenant = tenantId?.trim() ?? ''
  if (!user) return ''
  if (!tenant) return user
  return spaced ? `${user} @ ${tenant}` : `${user}@${tenant}`
}

export function statusIdentity(status: PlatformSessionStatus): string {
  return [
    status.connected,
    status.baseUrl ?? '',
    status.username ?? '',
    status.tenantId ?? '',
    (status.authorities ?? []).join(','),
  ].join('|')
}

export function canViewTemplatesFor(status: PlatformSessionStatus): boolean {
  const auths = new Set(status.authorities ?? [])
  return auths.has('ROLE_ADMIN') || auths.has('ROLE_TENANT_ADMIN') || auths.has('ROLE_AUDITOR')
}

export function isSamePlatformSession(
  live: PlatformSessionStatus,
  target: PlatformSessionStatus,
): boolean {
  return (
    live.connected &&
    (live.baseUrl ?? null) === (target.baseUrl ?? null) &&
    (live.username ?? null) === (target.username ?? null) &&
    (live.tenantId ?? null) === (target.tenantId ?? null)
  )
}

export function isSameAccountInSystemTenant(
  live: PlatformSessionStatus,
  before: PlatformSessionStatus,
): boolean {
  return (
    live.connected &&
    (live.baseUrl ?? null) === (before.baseUrl ?? null) &&
    (live.username ?? null) === (before.username ?? null) &&
    (!live.tenantId || live.tenantId === 'system')
  )
}
