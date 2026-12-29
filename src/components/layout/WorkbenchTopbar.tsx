import { useEffect, useRef, useState } from 'react'
import { Check, Copy, ExternalLink, FolderOpen, PanelRight, X } from 'lucide-react'

import { formatBytes } from '@/lib/format'
import type { FileSniffResult } from '@/types/toolkit'

export interface WorkbenchTopbarProps {
  sidebarOpen: boolean
  rightDrawerOpen: boolean
  hasRunningTasks?: boolean
  activeGroup: string
  activeTitle: string
  filePath: string
  sniff: FileSniffResult | null
  busy: boolean
  showFileSlot?: boolean
  onPickFile: () => void
  onClearFile: () => void
  onToggleRightDrawer: () => void
  onRevealFile: (path: string) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

export function WorkbenchTopbar({
  sidebarOpen,
  rightDrawerOpen,
  hasRunningTasks = false,
  activeGroup,
  activeTitle,
  filePath,
  sniff,
  busy,
  showFileSlot = true,
  onPickFile,
  onClearFile,
  onToggleRightDrawer,
  onRevealFile,
  onNotify,
}: WorkbenchTopbarProps) {
  const [copiedPath, setCopiedPath] = useState(false)
  const copyTimerRef = useRef<number | null>(null)

  useEffect(
    () => () => {
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
    },
    [],
  )

  async function copyCurrentPath() {
    if (!filePath) return
    try {
      await navigator.clipboard.writeText(filePath)
      setCopiedPath(true)
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
      copyTimerRef.current = window.setTimeout(() => {
        setCopiedPath(false)
        copyTimerRef.current = null
      }, 1400)
    } catch {
      onNotify('error', '复制文件路径失败')
    }
  }

  return (
    <header
      data-tauri-drag-region
      className={`flex h-10 shrink-0 items-center justify-between gap-4 border-b bg-[var(--canvas)] pr-4 transition-[padding-left,border-color] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
        sidebarOpen ? 'pl-5' : 'pl-[204px]'
      } ${rightDrawerOpen ? 'border-[var(--border)]/50' : 'border-transparent'}`}
    >
      <div data-tauri-drag-region className="flex min-w-0 items-center gap-1.5">
        <h1
          data-tauri-drag-region
          className="flex min-w-0 items-center gap-1.5 truncate text-sm tracking-tight"
        >
          <span className="shrink-0 font-normal text-[var(--muted-foreground)]">{activeGroup}</span>
          <span className="shrink-0 text-[var(--muted-foreground)]/45">/</span>
          <span className="truncate font-medium text-[var(--foreground)]">{activeTitle}</span>
        </h1>
      </div>

      <div className="flex min-w-0 items-center gap-2">
        {/* 全局统一文件上下文槽：纯目录模块（如批量重命名）自动隐藏 */}
        {showFileSlot && (
          <>
            {filePath ? (
              <div className="flex h-7 max-w-md items-center gap-1.5 rounded-lg bg-[var(--muted)]/60 px-2.5 text-xs transition hover:bg-[var(--muted)]/85">
                <button
                  type="button"
                  disabled={busy}
                  className="flex min-w-0 cursor-pointer items-center gap-1.5 rounded text-left transition hover:text-[var(--primary)] disabled:pointer-events-none disabled:opacity-60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                  title={`点击切换文件 (⌘O)\n${filePath}`}
                  onClick={onPickFile}
                >
                  <FolderOpen
                    className="h-3.5 w-3.5 shrink-0 text-[var(--muted-foreground)]"
                    strokeWidth={1.5}
                  />
                  <span className="truncate font-mono text-[var(--foreground)]">
                    {sniff?.fileName || filePath}
                  </span>
                </button>
                {sniff && (
                  <span className="shrink-0 font-mono tabular text-[var(--muted-foreground)]">
                    {formatBytes(sniff.byteSize)}
                  </span>
                )}
                <button
                  type="button"
                  className="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--card)] hover:text-[var(--foreground)]"
                  title="在访达 / 资源管理器中显示"
                  onClick={() => onRevealFile(filePath)}
                >
                  <ExternalLink className="h-3 w-3" strokeWidth={1.6} />
                </button>
                <button
                  type="button"
                  className="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--card)] hover:text-[var(--foreground)]"
                  title={copiedPath ? '已复制路径' : '复制绝对路径'}
                  onClick={() => void copyCurrentPath()}
                >
                  {copiedPath ? (
                    <Check className="h-3 w-3 text-[var(--success)]" strokeWidth={1.8} />
                  ) : (
                    <Copy className="h-3 w-3" strokeWidth={1.6} />
                  )}
                </button>
                {!busy && (
                  <button
                    type="button"
                    className="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--card)] hover:text-[var(--foreground)]"
                    title="关闭当前文件"
                    onClick={onClearFile}
                  >
                    <X className="h-3 w-3" strokeWidth={1.6} />
                  </button>
                )}
              </div>
            ) : (
              <button
                type="button"
                disabled={busy}
                className="ot-tip inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/75 hover:text-[var(--foreground)] active:scale-95 disabled:pointer-events-none disabled:opacity-45 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                data-tip="打开文件 ⌘O · 支持直接拖入"
                data-tip-align="end"
                aria-label="打开本地文件"
                onClick={onPickFile}
              >
                <FolderOpen className="h-[15px] w-[15px]" strokeWidth={1.5} />
              </button>
            )}
          </>
        )}

        {!rightDrawerOpen && (
          <button
            type="button"
            className="ot-tip relative inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/75 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            data-tip="任务活动 ⌘⇧\\"
            data-tip-align="end"
            aria-label="打开任务活动栏"
            onClick={onToggleRightDrawer}
          >
            <PanelRight className="h-[15px] w-[15px]" strokeWidth={1.5} />
            {hasRunningTasks && (
              <span className="absolute right-1 top-1 h-1.5 w-1.5 rounded-full bg-[var(--primary)] motion-safe:animate-pulse" />
            )}
          </button>
        )}
      </div>
    </header>
  )
}
