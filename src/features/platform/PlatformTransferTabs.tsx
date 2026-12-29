import { Download, UploadCloud } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'
import type { PlatformChannelSummary, PlatformUploadTarget } from '@/types/toolkit'

export interface PlatformTransferTabsProps {
  mode: 'upload' | 'errors'
  currentFilePath: string
  channels: PlatformChannelSummary[]
  targets: PlatformUploadTarget[]
  submitting: boolean
  channelCode: string
  resumeFileId: string
  confirmArrival: boolean
  errorFileId: string
  onChannelCodeChange: (value: string) => void
  onResumeFileIdChange: (value: string) => void
  onConfirmArrivalChange: (value: boolean) => void
  onErrorFileIdChange: (value: string) => void
  onStartUpload: () => void
  onDownloadErrors: () => void
}

export function PlatformTransferTabs({
  mode,
  currentFilePath,
  channels,
  targets,
  submitting,
  channelCode,
  resumeFileId,
  confirmArrival,
  errorFileId,
  onChannelCodeChange,
  onResumeFileIdChange,
  onConfirmArrivalChange,
  onErrorFileIdChange,
  onStartUpload,
  onDownloadErrors,
}: PlatformTransferTabsProps) {
  if (mode === 'upload') {
    return (
      <div className="flex flex-col gap-3.5">
        <div className="rounded-xl border border-[var(--border)]/80 bg-[var(--canvas)]/60 p-3">
          <div className="text-[11px] text-[var(--muted-foreground)]">当前待投递文件</div>
          <div className="mt-1 truncate font-mono text-[var(--foreground)]">
            {currentFilePath || '尚未打开文件（请先拖入或 ⌘O 选择本地文件）'}
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-medium text-[var(--muted-foreground)]">
              接收通道（channelCode）
            </span>
            {channels.length > 0 ? (
              <select
                value={channelCode}
                onChange={(event) => onChannelCodeChange(event.target.value)}
                className="ot-select"
              >
                {channels.map((channel) => (
                  <option key={channel.id} value={channel.channelCode}>
                    {channel.channelName} ({channel.channelCode})
                  </option>
                ))}
              </select>
            ) : (
              <input
                value={channelCode}
                onChange={(event) => onChannelCodeChange(event.target.value)}
                type="text"
                placeholder="如 SFTP_INBOUND_01"
                className="ot-input font-mono"
              />
            )}
          </label>
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-medium text-[var(--muted-foreground)]">
              断点续传 fileId（可选）
            </span>
            <input
              value={resumeFileId}
              onChange={(event) => onResumeFileIdChange(event.target.value)}
              type="text"
              placeholder="首次上传留空"
              className="ot-input font-mono"
            />
          </label>
        </div>

        <label className="inline-flex items-center gap-2 text-[var(--foreground)]">
          <input
            checked={confirmArrival}
            onChange={(event) => onConfirmArrivalChange(event.target.checked)}
            type="checkbox"
            className="rounded"
          />
          <span>全部分片合并完成后自动调用「确认文件到达」触发跑批</span>
        </label>

        {targets.length > 0 && (
          <div className="text-[11px] text-[var(--muted-foreground)]">
            已配置到达组目标：{targets.map((target) => target.fileGroupCode).join('、')}
          </div>
        )}

        <div className="flex justify-end">
          <UiButton variant="primary" disabled={!currentFilePath} onClick={onStartUpload}>
            <UploadCloud className="h-3.5 w-3.5" /> 开始 4 MiB 流式分片直投
          </UiButton>
        </div>
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-3.5">
      <div className="text-[var(--muted-foreground)]">
        输入平台批处理中报错的 <code className="font-mono">fileId</code>
        ，一键流式下载错误记录 CSV 到本地，并自动在 OttoK 中打开用于检索与坏行修复。
      </div>
      <div className="flex items-end gap-3">
        <label className="flex flex-1 flex-col gap-1">
          <span className="text-[11px] font-medium text-[var(--muted-foreground)]">
            平台文件 ID（fileId）
          </span>
          <input
            value={errorFileId}
            onChange={(event) => onErrorFileIdChange(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') onDownloadErrors()
            }}
            type="text"
            placeholder="例如 1024"
            className="ot-input font-mono"
          />
        </label>
        <UiButton variant="primary" disabled={submitting} onClick={onDownloadErrors}>
          <Download className="h-3.5 w-3.5" /> 拉取并打开排障
        </UiButton>
      </div>
    </div>
  )
}
