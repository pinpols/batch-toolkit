import { useEffect, useRef, useState } from 'react'
import { FolderOpen, Trash2 } from 'lucide-react'

import { clearTaskHistory, listTaskHistory } from '@/lib/ipc'
import { openLocalDataDir } from '@/lib/ipcOps'
import type { RunningTask } from '@/stores/taskQueue'
import type { TaskHistoryRecord, WorkbenchModule } from '@/types/toolkit'

export interface RightDrawerActivityTabProps {
  active: boolean
  runningTasks: RunningTask[]
  moduleTitles: Record<WorkbenchModule, string>
  historyVersion: number
  onOpenFile: (path: string, module?: WorkbenchModule) => void
  onRevealPath: (path: string) => void
  onJumpModule: (module: WorkbenchModule) => void
  onOpenPlatform?: () => void
  onCancelTask: (taskId: string) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

const formatTime = (ts: number) =>
  new Date(ts).toLocaleString('zh-CN', {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })

const formatHistoryLabel = (raw: string) =>
  raw
    .replace(/^正在/, '')
    .replace(/[….\s]+$/, '')
    .trim()

const statusDotClass = (status: TaskHistoryRecord['status']) =>
  status === 'success'
    ? 'bg-[var(--success)]'
    : status === 'error'
      ? 'bg-[var(--destructive)]'
      : 'bg-[var(--warning)]'

export function RightDrawerActivityTab({
  active,
  runningTasks,
  moduleTitles,
  historyVersion,
  onOpenFile,
  onRevealPath,
  onJumpModule,
  onOpenPlatform,
  onCancelTask,
  onNotify,
}: RightDrawerActivityTabProps) {
  const [records, setRecords] = useState<TaskHistoryRecord[]>([])
  const [loadingHistory, setLoadingHistory] = useState(false)
  const requestSeqRef = useRef(0)

  useEffect(() => {
    if (!active) return
    let disposed = false
    const seq = requestSeqRef.current + 1
    requestSeqRef.current = seq

    const load = async () => {
      await Promise.resolve()
      if (disposed || seq !== requestSeqRef.current) return
      setLoadingHistory(true)
      try {
        const next = await listTaskHistory(60)
        if (!disposed && seq === requestSeqRef.current) setRecords(next)
      } catch {
        if (!disposed && seq === requestSeqRef.current) setRecords([])
      } finally {
        if (!disposed && seq === requestSeqRef.current) setLoadingHistory(false)
      }
    }

    void load()
    return () => {
      disposed = true
    }
  }, [active, historyVersion])

  useEffect(
    () => () => {
      requestSeqRef.current += 1
    },
    [],
  )

  async function handleOpenDataDir() {
    try {
      await openLocalDataDir()
    } catch (e) {
      onNotify('error', String(e))
    }
  }

  async function handleClearHistory() {
    try {
      await clearTaskHistory()
      requestSeqRef.current += 1
      setLoadingHistory(false)
      setRecords([])
      onNotify('info', '已清空本地任务历史')
    } catch (e) {
      onNotify('error', String(e))
    }
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col text-xs">
      {runningTasks.length > 0 && (
        <div className="flex shrink-0 flex-col gap-2 border-b border-[var(--border)]/50 p-3">
          <div className="text-[11px] font-medium text-[var(--muted-foreground)]">
            运行中（{runningTasks.length}）
          </div>
          {runningTasks.map((task) => {
            const title = task.module === 'platform' ? 'OtterFlow 平台' : moduleTitles[task.module]
            return (
              <div
                key={`${task.module}:${task.id}`}
                className="rounded-lg border border-[var(--primary)]/25 bg-[var(--primary)]/6 p-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <button
                    type="button"
                    className="min-w-0 truncate text-left text-[11px] font-medium text-[var(--foreground)] hover:text-[var(--primary)]"
                    onClick={() => {
                      if (task.module === 'platform') {
                        onOpenPlatform?.()
                      } else {
                        onJumpModule(task.module)
                      }
                    }}
                  >
                    {title} · {task.label}
                  </button>
                  <button
                    type="button"
                    className="shrink-0 cursor-pointer text-[11px] text-[var(--destructive)] hover:underline"
                    onClick={() => onCancelTask(task.id)}
                  >
                    取消
                  </button>
                </div>
                {task.progress && (
                  <div className="mt-1.5 h-1 w-full overflow-hidden rounded-full bg-[var(--muted)]">
                    <div
                      className="h-full rounded-full bg-[var(--primary)] transition-[width] duration-150"
                      style={{
                        width: `${
                          task.progress.totalBytes > 0
                            ? Math.min(
                                100,
                                Math.round(
                                  (task.progress.bytesProcessed / task.progress.totalBytes) * 100,
                                ),
                              )
                            : 0
                        }%`,
                      }}
                    />
                  </div>
                )}
              </div>
            )
          })}
        </div>
      )}

      <div className="flex shrink-0 items-center justify-between border-b border-[var(--border)]/45 px-3 py-2">
        <span className="text-xs font-medium text-[var(--muted-foreground)]">
          最近记录
          {records.length > 0 && <span className="ml-1 font-mono tabular">({records.length})</span>}
        </span>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            className="inline-flex h-6 cursor-pointer items-center gap-1 rounded-md px-1.5 text-xs text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
            onClick={() => void handleOpenDataDir()}
          >
            <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.6} /> 目录
          </button>
          {records.length > 0 && (
            <button
              type="button"
              className="inline-flex h-6 cursor-pointer items-center gap-1 rounded-md px-1.5 text-xs text-[var(--muted-foreground)] transition hover:bg-[var(--destructive)]/10 hover:text-[var(--destructive)]"
              onClick={() => void handleClearHistory()}
            >
              <Trash2 className="h-3.5 w-3.5" strokeWidth={1.6} /> 清空
            </button>
          )}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto p-2">
        {loadingHistory ? (
          <div className="flex min-h-full items-center justify-center pb-12 text-[11px] text-[var(--muted-foreground)]">
            读取中…
          </div>
        ) : records.length === 0 ? (
          <div className="flex min-h-full flex-col items-center justify-center gap-1.5 pb-12 text-[11px] text-[var(--muted-foreground)]">
            暂无任务记录
          </div>
        ) : (
          <div className="flex flex-col gap-1">
            {records.map((item) => (
              <div
                key={item.id}
                className="group rounded-lg px-2.5 py-2 transition hover:bg-[var(--muted)]/55"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex min-w-0 items-center gap-1.5">
                    <span
                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${statusDotClass(item.status)}`}
                    />
                    <span className="truncate text-[13px] font-medium text-[var(--foreground)]">
                      {formatHistoryLabel(item.label)}
                    </span>
                    <span className="shrink-0 rounded bg-[var(--muted)]/85 px-1.5 py-0.5 text-[11px] leading-none text-[var(--muted-foreground)]">
                      {moduleTitles[item.module as WorkbenchModule] || item.module}
                    </span>
                  </div>
                  <span className="shrink-0 font-mono text-[11px] tabular text-[var(--muted-foreground)]">
                    {formatTime(item.timestampMs)}
                  </span>
                </div>
                <div className="mt-1 flex items-center justify-between gap-2 pl-3">
                  <p
                    className="min-w-0 truncate text-xs text-[var(--muted-foreground)]"
                    title={item.summary}
                  >
                    {item.summary || '已完成'}
                  </p>
                  {(item.inputPath || item.outputPath) && (
                    <div className="flex shrink-0 items-center gap-1 opacity-75 transition group-hover:opacity-100">
                      {item.inputPath && (
                        <button
                          type="button"
                          className="cursor-pointer rounded px-1.5 py-0.5 text-xs text-[var(--muted-foreground)] transition hover:bg-[var(--card)] hover:text-[var(--foreground)]"
                          onClick={() =>
                            onOpenFile(item.inputPath ?? '', item.module as WorkbenchModule)
                          }
                        >
                          重开
                        </button>
                      )}
                      {item.outputPath && (
                        <button
                          type="button"
                          className="cursor-pointer rounded px-1.5 py-0.5 text-xs font-medium text-[var(--primary)] transition hover:bg-[var(--primary)]/10"
                          onClick={() => onRevealPath(item.outputPath ?? '')}
                        >
                          定位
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
  )
}
