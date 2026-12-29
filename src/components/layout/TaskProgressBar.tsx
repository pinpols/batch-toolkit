import { X } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'
import { calcProgressPercent, formatBytes } from '@/lib/format'
import type { TaskProgress } from '@/types/toolkit'

export interface TaskProgressBarProps {
  label: string
  moduleTitle?: string
  isCurrentModule?: boolean
  progress: TaskProgress | null
  onCancel: () => void
  onJump: () => void
}

export function TaskProgressBar({
  label,
  moduleTitle,
  isCurrentModule = false,
  progress,
  onCancel,
  onJump,
}: TaskProgressBarProps) {
  const percent = progress ? calcProgressPercent(progress.bytesProcessed, progress.totalBytes) : 0

  return (
    <section className="rounded-xl border border-[var(--primary)]/30 bg-[var(--card)] px-3.5 py-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div className="flex min-w-0 items-center gap-2 font-medium text-[var(--foreground)]">
          {moduleTitle && (
            <button
              type="button"
              className={`shrink-0 rounded-md px-1.5 py-0.5 text-[11px] font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/40 ${
                isCurrentModule
                  ? 'bg-[var(--primary)]/14 text-[var(--primary)]'
                  : 'cursor-pointer bg-[var(--muted)] text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
              }`}
              title={isCurrentModule ? undefined : `切换到「${moduleTitle}」`}
              onClick={() => {
                if (!isCurrentModule) onJump()
              }}
            >
              {moduleTitle}
            </button>
          )}
          <span className="truncate">{label}</span>
          {progress ? (
            <span className="font-mono tabular text-[var(--primary)]">{percent}%</span>
          ) : (
            <span className="text-[11px] font-normal text-[var(--muted-foreground)]">处理中…</span>
          )}
        </div>
        <div className="flex items-center gap-3">
          {progress && (
            <span className="font-mono tabular text-[11px] text-[var(--muted-foreground)]">
              {formatBytes(progress.bytesProcessed)} / {formatBytes(progress.totalBytes)} ·{' '}
              {progress.linesProcessed.toLocaleString()} 行 · {progress.throughputMbS} MB/s
            </span>
          )}
          <UiButton size="sm" variant="destructive" onClick={onCancel}>
            <X className="h-3 w-3" /> 取消
          </UiButton>
        </div>
      </div>
      <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-[var(--muted)]">
        <div
          className="h-full rounded-full bg-[var(--primary)] transition-[width] duration-150"
          style={{ width: `${progress ? percent : 20}%` }}
        />
      </div>
    </section>
  )
}
