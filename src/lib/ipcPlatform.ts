import { Channel, invoke } from '@tauri-apps/api/core'

import { isTauriRuntime } from '@/lib/runtime'

import type {
  OttokSchemaContract,
  PlatformChannelSummary,
  PlatformErrorDownloadReport,
  PlatformFileTemplateSummary,
  PlatformLoginResult,
  PlatformSessionStatus,
  PlatformUploadReport,
  PlatformUploadRequest,
  PlatformUploadTarget,
  TaskProgress,
} from '@/types/toolkit'

export type PlatformProgressHandler = (progress: TaskProgress) => void

function makePlatformProgressChannel(onProgress?: PlatformProgressHandler): Channel<TaskProgress> {
  const channel = new Channel<TaskProgress>()
  if (onProgress) channel.onmessage = onProgress
  return channel
}

export async function platformLogin(
  baseUrl: string,
  username: string,
  password: string,
): Promise<PlatformLoginResult> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockPlatform')).mockPlatformLogin(baseUrl, username, password)
  return invoke<PlatformLoginResult>('cmd_platform_login', { baseUrl, username, password })
}

export async function platformLogout(): Promise<PlatformSessionStatus> {
  if (!isTauriRuntime()) return (await import('@/lib/mockPlatform')).mockPlatformLogout()
  return invoke<PlatformSessionStatus>('cmd_platform_logout')
}

export async function platformTemplateToSchema(
  template: PlatformFileTemplateSummary,
): Promise<OttokSchemaContract> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockPlatform')).mockPlatformTemplateToSchema(template)
  return invoke<OttokSchemaContract>('cmd_platform_template_to_schema', { template })
}

export async function platformListUploadTargets(): Promise<
  [PlatformUploadTarget[], PlatformChannelSummary[]]
> {
  if (!isTauriRuntime()) return (await import('@/lib/mockPlatform')).mockPlatformListUploadTargets()
  return invoke<[PlatformUploadTarget[], PlatformChannelSummary[]]>(
    'cmd_platform_list_upload_targets',
  )
}

export async function platformUploadChunked(
  taskId: string,
  request: PlatformUploadRequest,
  onProgress?: PlatformProgressHandler,
): Promise<PlatformUploadReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockPlatform')).mockPlatformUploadChunked(
      taskId,
      request,
      onProgress,
    )
  return invoke<PlatformUploadReport>('cmd_platform_upload_chunked', {
    taskId,
    request,
    onProgress: makePlatformProgressChannel(onProgress),
  })
}

export async function platformDownloadErrors(
  fileId: number,
  savePath: string,
): Promise<PlatformErrorDownloadReport> {
  if (!isTauriRuntime())
    return (await import('@/lib/mockPlatform')).mockPlatformDownloadErrors(fileId, savePath)
  return invoke<PlatformErrorDownloadReport>('cmd_platform_download_errors', { fileId, savePath })
}
