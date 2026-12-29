import { useEffect, useState } from 'react'
import { ClipboardList, ExternalLink, FolderOpen, Trash2, X } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'
import { clearTaskHistory, listTaskHistory } from '@/lib/ipc'
import { openLocalDataDir } from '@/lib/ipcOps'
import type { TaskHistoryRecord, WorkbenchModule } from '@/types/toolkit'

export interface TaskHistoryModalProps {
  open: boolean
  onClose: () => void
  onOpenFile: (path: string, module?: WorkbenchModule) => void
  onRevealPath: (path: string) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

const MODULE_LABELS: Record<string, string> = {
  inspect: '文件预检',
  sidecar: '清单验签',
  explore: '浏览检索',
  transform: '清洗转换',
  reconcile: '离线对账',
  maskMock: '脱敏造数',
  logOps: '日志分析',
  rename: '批量重命名',
  recipe: '流程编排',
  platform: 'OtterFlow 平台',
}

function formatTime(ts: number): string {
  try {
    return new Date(ts).toLocaleString('zh-CN', {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    })
  } catch {
    return String(ts)
  }
}

function formatHistoryLabel(raw: string): string {
  return raw
    .replace(/^正在/, '')
    .replace(/[….\s]+$/, '')
    .trim()
}

function statusDotClass(status: TaskHistoryRecord['status']): string {
  if (status === 'success') return 'bg-[var(--success)]'
  if (status === 'error') return 'bg-[var(--destructive)]'
  return 'bg-[var(--warning)]'
}

function statusLabel(status: TaskHistoryRecord['status']): string {
  if (status === 'success') return '成功'
  if (status === 'error') return '失败'
  return '已取消'
}

function TaskHistoryDialog({
  onClose,
  onOpenFile,
  onRevealPath,
  onNotify,
}: Omit<TaskHistoryModalProps, 'open'>) {
  const [records, setRecords] = useState<TaskHistoryRecord[]>([])
  const [loading, setLoading] = useState(true)

  useEffect(() => {
    let alive = true
    void listTaskHistory(100)
      .then((next) => {
        if (alive) setRecords(next)
      })
      .catch((e) => {
        if (alive) onNotify('error', String(e))
      })
      .finally(() => {
        if (alive) setLoading(false)
      })
    return () => {
      alive = false
    }
  }, [onNotify])

  async function handleClear() {
    try {
      await clearTaskHistory()
      setRecords([])
      onNotify('info', '已清空本地任务历史')
    } catch (e) {
      onNotify('error', String(e))
    }
  }

  async function handleOpenDataDir() {
    try {
      await openLocalDataDir()
    } catch (e) {
      onNotify('error', String(e))
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 px-4 backdrop-blur-xs"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div className="flex max-h-[82vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl">
        <div className="flex items-center justify-between border-b border-[var(--border)]/80 px-4 py-2.5 text-xs">
          <div className="flex items-center gap-2 font-semibold text-[var(--foreground)]">
            <ClipboardList className="h-4 w-4 text-[var(--primary)]" />
            <span>任务历史</span>
            {records.length > 0 && (
              <span className="font-mono text-[11px] font-normal tabular text-[var(--muted-foreground)]">
                {records.length}
              </span>
            )}
          </div>
          <div className="flex items-center gap-1">
            <UiButton size="sm" variant="ghost" onClick={() => void handleOpenDataDir()}>
              <FolderOpen className="h-3.5 w-3.5" /> 打开目录
            </UiButton>
            {records.length > 0 && (
              <UiButton size="sm" variant="ghost" onClick={() => void handleClear()}>
                <Trash2 className="h-3.5 w-3.5" /> 清空
              </UiButton>
            )}
            <button
              type="button"
              className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              aria-label="关闭历史窗口"
              onClick={onClose}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto">
          {loading ? (
            <div className="py-10 text-center text-xs text-[var(--muted-foreground)]">
              正在读取本地历史记录…
            </div>
          ) : records.length === 0 ? (
            <div className="flex flex-col items-center gap-1.5 py-14 text-center">
              <div className="text-xs font-medium text-[var(--foreground)]">暂无执行记录</div>
              <p className="text-[11px] text-[var(--muted-foreground)]">
                任务完成后将自动记录于本地
              </p>
            </div>
          ) : (
            <div className="divide-y divide-[var(--border)]/60">
              {records.map((item) => (
                <div
                  key={item.id}
                  className="px-4 py-2.5 text-xs transition hover:bg-[var(--muted)]/35"
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex min-w-0 items-center gap-2">
                      <span
                        className={`h-2 w-2 shrink-0 rounded-full ${statusDotClass(item.status)}`}
                        title={statusLabel(item.status)}
                      />
                      <span className="truncate font-medium text-[var(--foreground)]">
                        {formatHistoryLabel(item.label)}
                      </span>
                      <span className="shrink-0 rounded bg-[var(--muted)]/80 px-1.5 py-0.5 text-[11px] leading-none text-[var(--muted-foreground)]">
                        {MODULE_LABELS[item.module] || item.module}
                      </span>
                    </div>
                    <span className="shrink-0 font-mono text-[11px] tabular text-[var(--muted-foreground)]">
                      {formatTime(item.timestampMs)} · {item.durationMs}ms
                    </span>
                  </div>

                  <div className="mt-1 flex items-center justify-between gap-3 pl-4">
                    <p
                      className="min-w-0 flex-1 truncate text-[11px] text-[var(--muted-foreground)]"
                      title={item.summary}
                    >
                      {item.summary || '已完成'}
                    </p>
                    {(item.inputPath || item.outputPath) && (
                      <div className="flex shrink-0 items-center gap-1.5">
                        {item.inputPath && (
                          <button
                            type="button"
                            className="inline-flex min-h-6 cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
                            title={item.inputPath}
                            onClick={() => {
                              onOpenFile(item.inputPath ?? '', item.module as WorkbenchModule)
                              onClose()
                            }}
                          >
                            <FolderOpen className="h-3 w-3" />
                            重开
                          </button>
                        )}
                        {item.outputPath && (
                          <button
                            type="button"
                            className="inline-flex min-h-6 cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-[var(--primary)] transition hover:bg-[var(--primary)]/10"
                            title={item.outputPath}
                            onClick={() => onRevealPath(item.outputPath ?? '')}
                          >
                            <ExternalLink className="h-3 w-3" />
                            输出位置
                          </button>
                        )}
                      </div>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}

export function TaskHistoryModal({ open, ...dialogProps }: TaskHistoryModalProps) {
  if (!open) return null
  return <TaskHistoryDialog {...dialogProps} />
}
