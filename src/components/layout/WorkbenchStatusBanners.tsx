import { AlertCircle, CheckCircle2, ExternalLink, X } from 'lucide-react'

import { TaskProgressBar } from '@/components/layout/TaskProgressBar'
import type { RunningTask } from '@/stores/taskQueue'
import type { InterruptedTask, WorkbenchModule } from '@/types/toolkit'

export interface WorkbenchNotice {
  kind: 'info' | 'error'
  message: string
  targetModule?: WorkbenchModule
  actionLabel?: string
  revealPath?: string
}

export interface WorkbenchStatusBannersProps {
  interruptedTasks: InterruptedTask[]
  fatalError: string | null
  runningTasks: RunningTask[]
  activeModule: WorkbenchModule
  moduleTitles: Record<WorkbenchModule, string>
  notice: WorkbenchNotice | null
  onRecoverInterrupted: () => void
  onDismissInterrupted: () => void
  onDismissFatal: () => void
  onJumpModule: (module: WorkbenchModule) => void
  onOpenPlatform?: () => void
  onCancelTask: (taskId: string) => void
  onRevealPath: (path: string) => void
  onDismissNotice: () => void
  onPauseNoticeTimer: () => void
  onResumeNoticeTimer: () => void
}

export function WorkbenchStatusBanners({
  interruptedTasks,
  fatalError,
  runningTasks,
  activeModule,
  moduleTitles,
  notice,
  onRecoverInterrupted,
  onDismissInterrupted,
  onDismissFatal,
  onJumpModule,
  onOpenPlatform,
  onCancelTask,
  onRevealPath,
  onDismissNotice,
  onPauseNoticeTimer,
  onResumeNoticeTimer,
}: WorkbenchStatusBannersProps) {
  return (
    <>
      {interruptedTasks.length > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[var(--warning)]/40 bg-[var(--warning)]/10 px-4 py-2.5 text-xs text-[var(--foreground)]">
          <span className="min-w-0 truncate">
            检测到上次异常退出时有 {interruptedTasks.length} 个未完成任务（
            {interruptedTasks.map((t) => t.label).join('、')}
            ），输出文件已自动原子保护。
          </span>
          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              className="cursor-pointer rounded-md bg-[var(--warning)]/20 px-2 py-0.5 text-[11px] font-medium text-[var(--foreground)] transition hover:opacity-85"
              onClick={onRecoverInterrupted}
            >
              回到任务页
            </button>
            <button
              type="button"
              className="cursor-pointer rounded-md px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] hover:text-[var(--foreground)]"
              onClick={onDismissInterrupted}
            >
              忽略
            </button>
          </div>
        </div>
      )}

      {fatalError && (
        <div className="flex items-center justify-between gap-3 rounded-xl border border-[var(--destructive)]/40 bg-[var(--destructive)]/10 px-4 py-3 text-xs text-[var(--destructive)]">
          <span className="truncate">界面发生意外异常：{fatalError}</span>
          <button
            type="button"
            className="shrink-0 cursor-pointer rounded-lg border border-[var(--destructive)]/40 px-2.5 py-1 text-[11px] font-medium transition hover:bg-[var(--destructive)]/15"
            onClick={onDismissFatal}
          >
            忽略并恢复
          </button>
        </div>
      )}

      {runningTasks.length > 0 && (
        <div className="flex shrink-0 flex-col gap-2">
          {runningTasks.map((task) => {
            const title = task.module === 'platform' ? 'OtterFlow 平台' : moduleTitles[task.module]
            return (
              <TaskProgressBar
                key={`${task.module}:${task.id}`}
                label={task.label}
                moduleTitle={title}
                isCurrentModule={task.module !== 'platform' && activeModule === task.module}
                progress={task.progress}
                onJump={() => {
                  if (task.module === 'platform') {
                    onOpenPlatform?.()
                  } else {
                    onJumpModule(task.module)
                  }
                }}
                onCancel={() => onCancelTask(task.id)}
              />
            )
          })}
        </div>
      )}

      {notice && (
        <div
          className={`flex items-center justify-between gap-2 rounded-lg border px-3.5 py-2 text-xs ${
            notice.kind === 'error'
              ? 'border-[var(--destructive)]/30 bg-[var(--destructive)]/10 text-[var(--destructive)]'
              : 'border-[var(--primary)]/25 bg-[var(--primary)]/10 text-[var(--primary)]'
          }`}
          onMouseEnter={onPauseNoticeTimer}
          onMouseLeave={onResumeNoticeTimer}
        >
          <div className="flex min-w-0 items-center gap-2">
            {notice.kind === 'error' ? (
              <AlertCircle className="h-3.5 w-3.5 shrink-0" />
            ) : (
              <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
            )}
            <span className="truncate">{notice.message}</span>
            {notice.revealPath && (
              <button
                type="button"
                className="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-md bg-[var(--primary)]/14 px-2 py-0.5 text-[11px] font-medium text-[var(--primary)] transition hover:opacity-85"
                onClick={() => notice.revealPath && onRevealPath(notice.revealPath)}
              >
                <ExternalLink className="h-3 w-3" /> 打开位置
              </button>
            )}
            {notice.kind !== 'error' &&
              notice.targetModule &&
              notice.targetModule !== activeModule && (
                <button
                  type="button"
                  className="shrink-0 cursor-pointer rounded-md bg-[var(--primary)]/14 px-2 py-0.5 text-[11px] font-medium text-[var(--primary)] transition hover:opacity-85"
                  onClick={() => {
                    if (notice.targetModule) onJumpModule(notice.targetModule)
                    onDismissNotice()
                  }}
                >
                  {notice.actionLabel || '查看结果 →'}
                </button>
              )}
          </div>
          <button
            type="button"
            className="inline-flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded opacity-70 transition hover:opacity-100"
            title="关闭提示 (Esc)"
            onClick={onDismissNotice}
          >
            <X className="h-3 w-3" />
          </button>
        </div>
      )}
    </>
  )
}
