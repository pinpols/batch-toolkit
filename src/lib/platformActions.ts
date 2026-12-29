import { formatBytes } from '@/lib/format'
import {
  createTaskId,
  pickSavePath,
  platformDownloadErrors,
  platformTemplateToSchema,
  platformUploadChunked,
  writeTextFile,
} from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type { PlatformFileTemplateSummary, TaskProgress } from '@/types/toolkit'

export async function exportPlatformTemplateSchema(
  tpl: PlatformFileTemplateSummary,
): Promise<string | null> {
  const schema = await platformTemplateToSchema(tpl)
  const savePath = await pickSavePath(`${tpl.templateCode.toLowerCase()}.ottok-schema.json`)
  if (!savePath) return null
  await writeTextFile(savePath, JSON.stringify(schema, null, 2))
  return `已保存平台契约模板：${savePath}`
}

export async function runPlatformChunkUpload(params: {
  currentFilePath: string
  channelCode: string
  resumeFileId: string
  confirmArrival: boolean
  onStart: (taskId: string, label: string, inputPath: string) => void
  onProgress: (progress: TaskProgress) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
  onEnd: (outcome?: TaskOutcome) => void
}): Promise<string | null> {
  if (!params.currentFilePath) return '请先在工作台打开要上传的本地文件'
  const code = params.channelCode.trim()
  if (!code) return '请选择或填写平台通道编码（channelCode）'
  const resumeId = params.resumeFileId.trim() ? Number(params.resumeFileId.trim()) : null
  if (resumeId !== null && (!Number.isInteger(resumeId) || resumeId <= 0)) {
    return '续传 fileId 必须为正整数'
  }
  const taskId = createTaskId('platform-upload')
  params.onStart(taskId, `平台分片直投（${code}）`, params.currentFilePath)
  let outcome: TaskOutcome = { status: 'error', summary: '平台分片直投未完成' }
  try {
    const report = await platformUploadChunked(
      taskId,
      {
        filePath: params.currentFilePath,
        channelCode: code,
        confirmArrival: params.confirmArrival,
        resumeFileId: resumeId,
      },
      params.onProgress,
    )
    const summary = `直投完成（fileId=${report.fileId}，共 ${report.totalChunks} 片，续传跳过 ${report.skippedChunks} 片，${formatBytes(report.totalBytes)}）`
    outcome = { status: 'success', summary }
    params.onNotify('info', summary)
  } catch (e) {
    outcome = taskOutcomeFromError(e)
    params.onNotify('error', String(e))
  } finally {
    params.onEnd(outcome)
  }
  return null
}

export async function runPlatformErrorDownload(
  rawFileId: string,
): Promise<{ savedPath: string; message: string } | null> {
  const id = Number(rawFileId.trim())
  if (!Number.isInteger(id) || id <= 0) {
    throw new Error('请输入有效的平台文件 ID（正整数）')
  }
  const savePath = await pickSavePath(`file-${id}-errors.csv`)
  if (!savePath) return null
  const res = await platformDownloadErrors(id, savePath)
  return {
    savedPath: res.savedPath,
    message: `已拉取错误行（${formatBytes(res.bytesWritten)}）：${res.savedPath}`,
  }
}
