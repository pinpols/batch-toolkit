import type { CSSProperties } from 'react'
import { Upload } from 'lucide-react'

import { ErrorBoundary } from '@/app/ErrorBoundary'
import { ModulePanel } from '@/app/ModulePanel'
import { WorkbenchRightDrawer } from '@/components/layout/WorkbenchRightDrawer'
import { WorkbenchStatusBanners } from '@/components/layout/WorkbenchStatusBanners'
import type { WorkbenchNotice } from '@/components/layout/WorkbenchStatusBanners'
import { WorkbenchTopbar } from '@/components/layout/WorkbenchTopbar'
import { MODULE_GROUPS, MODULE_ORDER, MODULE_TITLES } from '@/hooks/useWorkbenchPrefs'
import { useIsModuleBusy, type RunningTask, type TaskOutcome } from '@/stores/taskQueue'
import type {
  FileSniffResult,
  InterruptedTask,
  TaskProgress,
  WorkbenchModule,
} from '@/types/toolkit'

export interface DroppedDirs {
  rename: string
  sidecar: string
  inspect: string
}

export interface WorkbenchProps {
  sidebarOpen: boolean
  activeModule: WorkbenchModule
  visitedModules: Set<WorkbenchModule>
  rightDrawerOpen: boolean
  rightDrawerShellClass: string
  rightDrawerShellStyle?: CSSProperties
  runningTasks: RunningTask[]
  isDragging: boolean
  filePath: string
  fileVersion?: number
  sniff: FileSniffResult | null
  droppedDirs: DroppedDirs
  jumpTargetLine: number | null
  jumpTargetSeq?: number
  interruptedTasks: InterruptedTask[]
  fatalError: string | null
  historyVersion: number
  notice: WorkbenchNotice | null
  onPickFile: () => void
  onClearFile: () => void
  onRevealPath: (path: string) => void
  onToggleRightDrawer: () => void
  onSelectModule: (module: WorkbenchModule) => void
  onOpenPlatform?: () => void
  onJumpToLine: (lineNumber: number) => void
  onTaskStart: (
    module: WorkbenchModule,
    taskId: string,
    label: string,
    inputPath?: string | null,
  ) => void
  onTaskProgress: (module: WorkbenchModule, taskId: string, progress: TaskProgress) => void
  onTaskEnd: (module: WorkbenchModule, taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string, module?: WorkbenchModule) => void
  onRecoverInterrupted: () => void
  onDismissInterrupted: () => void
  onDismissFatal: () => void
  onCancelTask: (taskId: string) => void
  onDismissNotice: () => void
  onPauseNoticeTimer: () => void
  onResumeNoticeTimer: () => void
  onOpenHistoryFile: (path: string, module?: WorkbenchModule) => void
  onFrontendError: (error: unknown) => void
}

interface ModulePanelSlotProps {
  module: WorkbenchModule
  active: boolean
  filePath: string
  fileVersion?: number
  sniff: FileSniffResult | null
  droppedDir: string
  jumpTargetLine: number | null
  jumpTargetSeq?: number
  onJumpToLine: (lineNumber: number) => void
  onTaskStart: (
    module: WorkbenchModule,
    taskId: string,
    label: string,
    inputPath?: string | null,
  ) => void
  onTaskProgress: (module: WorkbenchModule, taskId: string, progress: TaskProgress) => void
  onTaskEnd: (module: WorkbenchModule, taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string, module?: WorkbenchModule) => void
  onFrontendError: (error: unknown) => void
}

function ModulePanelSlot({
  module,
  active,
  filePath,
  fileVersion,
  sniff,
  droppedDir,
  jumpTargetLine,
  jumpTargetSeq,
  onJumpToLine,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
  onFrontendError,
}: ModulePanelSlotProps) {
  const busy = useIsModuleBusy(module)

  return (
    <div
      hidden={!active}
      aria-hidden={!active}
      inert={!active ? true : undefined}
      data-module-panel={module}
      data-active={active ? 'true' : 'false'}
      data-busy={busy ? 'true' : 'false'}
      className="flex min-h-0 flex-1 flex-col gap-4"
    >
      <ErrorBoundary moduleTitle={MODULE_TITLES[module]} onError={onFrontendError}>
        <ModulePanel
          module={module}
          filePath={filePath}
          fileVersion={fileVersion}
          sniff={sniff}
          droppedDir={droppedDir}
          busy={busy}
          jumpTargetLine={jumpTargetLine}
          jumpTargetSeq={jumpTargetSeq}
          onJumpToLine={onJumpToLine}
          onTaskStart={onTaskStart}
          onTaskProgress={onTaskProgress}
          onTaskEnd={onTaskEnd}
          onNotify={onNotify}
        />
      </ErrorBoundary>
    </div>
  )
}

/** 主工作区：顶栏、状态横幅、惰性挂载保活面板、拖放浮层与右侧活动抽屉。 */
export function Workbench({
  sidebarOpen,
  activeModule,
  visitedModules,
  rightDrawerOpen,
  rightDrawerShellClass,
  rightDrawerShellStyle,
  runningTasks,
  isDragging,
  filePath,
  fileVersion = 0,
  sniff,
  droppedDirs,
  jumpTargetLine,
  jumpTargetSeq,
  interruptedTasks,
  fatalError,
  historyVersion,
  notice,
  onPickFile,
  onClearFile,
  onRevealPath,
  onToggleRightDrawer,
  onSelectModule,
  onOpenPlatform,
  onJumpToLine,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
  onRecoverInterrupted,
  onDismissInterrupted,
  onDismissFatal,
  onCancelTask,
  onDismissNotice,
  onPauseNoticeTimer,
  onResumeNoticeTimer,
  onOpenHistoryFile,
  onFrontendError,
}: WorkbenchProps) {
  const visibleModules = MODULE_ORDER.filter((module) => visitedModules.has(module))

  function droppedDirFor(module: WorkbenchModule): string {
    if (module === 'rename') return droppedDirs.rename
    if (module === 'sidecar') return droppedDirs.sidecar
    if (module === 'inspect') return droppedDirs.inspect
    return ''
  }

  return (
    <main
      className={`relative my-1 mr-1 flex min-h-0 min-w-0 flex-1 select-text overflow-hidden rounded-xl border bg-[var(--canvas)] shadow-2xs transition-colors duration-150 ${
        sidebarOpen ? 'ml-0' : 'ml-1'
      } ${isDragging ? 'border-dashed border-[var(--primary)]' : 'border-[var(--border)]/75'}`}
    >
      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        <WorkbenchTopbar
          sidebarOpen={sidebarOpen}
          rightDrawerOpen={rightDrawerOpen}
          hasRunningTasks={runningTasks.length > 0}
          activeGroup={MODULE_GROUPS[activeModule]}
          activeTitle={MODULE_TITLES[activeModule]}
          filePath={filePath}
          sniff={sniff}
          busy={false}
          showFileSlot={activeModule !== 'rename'}
          onPickFile={onPickFile}
          onClearFile={onClearFile}
          onToggleRightDrawer={onToggleRightDrawer}
          onRevealFile={onRevealPath}
          onNotify={onNotify}
        />

        <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto px-5 py-4">
          <div className="@container mx-auto flex min-h-0 w-full max-w-6xl flex-1 flex-col gap-4">
            <WorkbenchStatusBanners
              interruptedTasks={interruptedTasks}
              fatalError={fatalError}
              runningTasks={runningTasks}
              activeModule={activeModule}
              moduleTitles={MODULE_TITLES}
              notice={notice}
              onRecoverInterrupted={onRecoverInterrupted}
              onDismissInterrupted={onDismissInterrupted}
              onDismissFatal={onDismissFatal}
              onJumpModule={onSelectModule}
              onOpenPlatform={onOpenPlatform}
              onCancelTask={onCancelTask}
              onRevealPath={onRevealPath}
              onDismissNotice={onDismissNotice}
              onPauseNoticeTimer={onPauseNoticeTimer}
              onResumeNoticeTimer={onResumeNoticeTimer}
            />

            <div className="flex min-h-0 flex-1 flex-col gap-4">
              {visibleModules.map((module) => (
                <ModulePanelSlot
                  key={module}
                  module={module}
                  active={activeModule === module}
                  filePath={filePath}
                  fileVersion={fileVersion}
                  sniff={sniff}
                  droppedDir={droppedDirFor(module)}
                  jumpTargetLine={jumpTargetLine}
                  jumpTargetSeq={jumpTargetSeq}
                  onJumpToLine={onJumpToLine}
                  onTaskStart={onTaskStart}
                  onTaskProgress={onTaskProgress}
                  onTaskEnd={onTaskEnd}
                  onNotify={onNotify}
                  onFrontendError={onFrontendError}
                />
              ))}
            </div>
          </div>
        </div>
      </div>

      {isDragging && (
        <div className="pointer-events-none absolute inset-0 z-30 flex items-center justify-center bg-[var(--canvas)]/80 backdrop-blur-xs">
          <div className="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-[var(--primary)]/70 bg-[var(--card)]/95 px-8 py-6 text-center shadow-lg">
            <span className="inline-flex h-10 w-10 items-center justify-center rounded-xl bg-[var(--primary)]/14 text-[var(--primary)]">
              <Upload className="h-5 w-5" />
            </span>
            <div className="text-sm font-semibold text-[var(--foreground)]">松手打开文件</div>
            <div className="text-xs text-[var(--muted-foreground)]">
              自动识别文件格式，全程本地处理、不上传数据
            </div>
          </div>
        </div>
      )}

      <div
        className={`h-full overflow-hidden motion-reduce:transition-none ${rightDrawerShellClass}`}
        style={rightDrawerShellStyle}
        aria-hidden={!rightDrawerOpen}
        data-right-drawer-shell
      >
        <WorkbenchRightDrawer
          sidebarOpen={sidebarOpen}
          runningTasks={runningTasks}
          moduleTitles={MODULE_TITLES}
          historyVersion={historyVersion}
          onOpenFile={onOpenHistoryFile}
          onRevealPath={onRevealPath}
          onJumpModule={onSelectModule}
          onOpenPlatform={onOpenPlatform}
          onCancelTask={onCancelTask}
          onNotify={onNotify}
        />
      </div>
    </main>
  )
}
