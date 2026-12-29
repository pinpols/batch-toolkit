import { useCallback, useEffect, useRef } from 'react'
import type { PointerEvent as ReactPointerEvent } from 'react'
import { Activity, Maximize2, Minimize2, PanelRight } from 'lucide-react'

import { RightDrawerActivityTab } from '@/components/layout/RightDrawerActivityTab'
import { MIN_MAIN_PANE_WIDTH, useRightDrawer } from '@/hooks/useRightDrawer'
import type { RunningTask } from '@/stores/taskQueue'
import type { WorkbenchModule } from '@/types/toolkit'

export interface WorkbenchRightDrawerProps {
  sidebarOpen: boolean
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

export function WorkbenchRightDrawer({
  sidebarOpen,
  runningTasks,
  moduleTitles,
  historyVersion,
  onOpenFile,
  onRevealPath,
  onJumpModule,
  onOpenPlatform,
  onCancelTask,
  onNotify,
}: WorkbenchRightDrawerProps) {
  const {
    rightDrawerOpen,
    rightDrawerWidth,
    rightDrawerExpanded,
    isResizingRightDrawer,
    customDetail,
    closeDrawer,
    toggleDrawerExpanded,
    setDrawerExpanded,
    setResizingRightDrawer,
    clearDetail,
    setDrawerWidth,
    clampDrawerWidth,
    resetDrawerWidth,
  } = useRightDrawer()

  const drawerRef = useRef<HTMLElement | null>(null)
  const dragStartXRef = useRef(0)
  const dragStartWidthRef = useRef(0)

  const getMaxAllowedWidth = useCallback((): number => {
    const mainEl = drawerRef.current?.closest('main')
    if (!mainEl) return 960
    return Math.floor(mainEl.getBoundingClientRect().width - MIN_MAIN_PANE_WIDTH)
  }, [])

  const onResizeMove = useCallback(
    (event: PointerEvent) => {
      setDrawerWidth(
        dragStartWidthRef.current + (dragStartXRef.current - event.clientX),
        getMaxAllowedWidth(),
      )
    },
    [getMaxAllowedWidth, setDrawerWidth],
  )

  const stopResize = useCallback(
    function stopResizeHandler() {
      setResizingRightDrawer(false)
      window.removeEventListener('pointermove', onResizeMove)
      window.removeEventListener('pointerup', stopResizeHandler)
      window.removeEventListener('pointercancel', stopResizeHandler)
      document.body.style.cursor = ''
    },
    [onResizeMove, setResizingRightDrawer],
  )

  const startResize = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      event.preventDefault()
      dragStartXRef.current = event.clientX
      setDrawerExpanded(false)
      setResizingRightDrawer(true)
      const renderedWidth = drawerRef.current?.getBoundingClientRect().width
      dragStartWidthRef.current =
        renderedWidth && renderedWidth >= 200 ? Math.round(renderedWidth) : rightDrawerWidth
      window.addEventListener('pointermove', onResizeMove)
      window.addEventListener('pointerup', stopResize)
      window.addEventListener('pointercancel', stopResize)
      document.body.style.cursor = 'col-resize'
    },
    [onResizeMove, rightDrawerWidth, setDrawerExpanded, setResizingRightDrawer, stopResize],
  )

  const handleResetWidth = useCallback(() => {
    resetDrawerWidth(getMaxAllowedWidth())
  }, [getMaxAllowedWidth, resetDrawerWidth])

  useEffect(() => {
    function syncMaxWidth() {
      if (!rightDrawerOpen || rightDrawerExpanded) return
      clampDrawerWidth(getMaxAllowedWidth())
    }
    syncMaxWidth()
    const mainEl = drawerRef.current?.closest('main')
    let observer: ResizeObserver | null = null
    if (mainEl && typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(() => syncMaxWidth())
      observer.observe(mainEl)
    }
    window.addEventListener('resize', syncMaxWidth)
    return () => {
      observer?.disconnect()
      window.removeEventListener('resize', syncMaxWidth)
    }
  }, [clampDrawerWidth, getMaxAllowedWidth, rightDrawerExpanded, rightDrawerOpen])

  useEffect(
    () => () => {
      stopResize()
    },
    [stopResize],
  )

  // 抽屉展开/收起时由外部 hooks 控制宽度；重挂载后清理已知的全局拖拽光标状态
  useEffect(() => {
    if (!isResizingRightDrawer) document.body.style.cursor = ''
  }, [isResizingRightDrawer])

  return (
    <aside
      ref={drawerRef}
      className={`relative flex h-full w-full min-w-[240px] select-text flex-col bg-[var(--canvas)] ${
        rightDrawerExpanded ? '' : 'border-l border-[var(--border)]/65'
      }`}
    >
      {/* 左侧边缘隐形拖拽调宽手柄（全宽展开态隐藏；8px 舒适命中区，双击恢复默认 300px） */}
      {!rightDrawerExpanded && (
        <div
          role="separator"
          aria-orientation="vertical"
          aria-label="调整右侧栏宽度"
          title="拖动调整宽度，双击恢复默认"
          className="absolute bottom-0 left-0 top-0 z-30 w-2 cursor-col-resize select-none"
          onPointerDown={startResize}
          onDoubleClick={handleResetWidth}
        />
      )}

      {/* 单层 40px 顶栏（与左侧主顶栏严格等高同轴） */}
      <div
        data-tauri-drag-region
        className={`flex h-10 shrink-0 items-center justify-between border-b border-[var(--border)]/50 pr-4 ${
          rightDrawerExpanded && !sidebarOpen ? 'pl-[204px]' : 'pl-3.5'
        }`}
      >
        <div className="inline-flex items-center gap-1.5 text-sm font-medium text-[var(--foreground)]">
          <Activity className="h-3.5 w-3.5 text-[var(--muted-foreground)]" strokeWidth={1.6} />
          <span>活动</span>
          {runningTasks.length > 0 && (
            <span className="h-1.5 w-1.5 rounded-full bg-[var(--primary)] motion-safe:animate-pulse" />
          )}
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            className="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/75 hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            data-tip={rightDrawerExpanded ? '还原分栏' : '展开全宽'}
            data-tip-align="end"
            aria-label={rightDrawerExpanded ? '还原分栏' : '展开全宽'}
            onClick={toggleDrawerExpanded}
          >
            {rightDrawerExpanded ? (
              <Minimize2 className="h-[15px] w-[15px]" strokeWidth={1.5} />
            ) : (
              <Maximize2 className="h-[15px] w-[15px]" strokeWidth={1.5} />
            )}
          </button>
          <button
            type="button"
            className="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-[var(--muted)]/80 text-[var(--foreground)] transition hover:bg-[var(--muted)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            data-tip="收起右侧栏 ⌘⇧\\"
            data-tip-align="end"
            aria-label="收起右侧栏"
            onClick={closeDrawer}
          >
            <PanelRight className="h-[15px] w-[15px]" strokeWidth={1.5} />
          </button>
        </div>
      </div>

      {/* 任意业务面板通过 useRightDrawer().inspectDetail(...) 推送的上下文详情卡片 */}
      {customDetail && (
        <div className="shrink-0 border-b border-[var(--border)]/50 bg-[var(--card)]/70 p-3 text-xs">
          <div className="flex items-start justify-between gap-2">
            <div className="min-w-0">
              <div className="truncate text-xs font-semibold text-[var(--foreground)]">
                {customDetail.title}
              </div>
              {customDetail.subtitle && (
                <div className="mt-0.5 truncate font-mono text-[11px] text-[var(--muted-foreground)]">
                  {customDetail.subtitle}
                </div>
              )}
            </div>
            <button
              type="button"
              className="shrink-0 cursor-pointer rounded px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              onClick={clearDetail}
            >
              关闭
            </button>
          </div>
          {customDetail.fields && customDetail.fields.length > 0 && (
            <div className="mt-2 flex flex-col gap-1.5 border-t border-[var(--border)]/45 pt-2">
              {customDetail.fields.map((f) => (
                <div
                  key={f.label}
                  className="flex items-baseline justify-between gap-2 text-[11px]"
                >
                  <span className="shrink-0 text-[var(--muted-foreground)]">{f.label}</span>
                  <span
                    className={`min-w-0 truncate text-right text-[var(--foreground)] ${
                      f.mono !== false ? 'font-mono tabular' : ''
                    }`}
                    title={f.value}
                  >
                    {f.value}
                  </span>
                </div>
              ))}
            </div>
          )}
          {customDetail.rawText && (
            <pre className="mt-2 max-h-48 overflow-auto rounded-md bg-[var(--muted)]/60 p-2 font-mono text-[11px] leading-relaxed text-[var(--foreground)]">
              {customDetail.rawText}
            </pre>
          )}
        </div>
      )}

      {/* 任务活动（运行队列 + 高密度圆角历史流） */}
      <RightDrawerActivityTab
        active={rightDrawerOpen}
        runningTasks={runningTasks}
        moduleTitles={moduleTitles}
        historyVersion={historyVersion}
        onOpenFile={onOpenFile}
        onRevealPath={onRevealPath}
        onJumpModule={onJumpModule}
        onOpenPlatform={onOpenPlatform}
        onCancelTask={onCancelTask}
        onNotify={onNotify}
      />
    </aside>
  )
}
