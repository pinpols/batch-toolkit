import { MockTaskDemo } from '@/app/MockTaskDemo'
import { ExplorePanel } from '@/features/explore/ExplorePanel'
import { InspectPanel } from '@/features/inspect/InspectPanel'
import { LogAnalyzerPanel } from '@/features/log/LogAnalyzerPanel'
import { MaskMockPanel } from '@/features/maskMock/MaskMockPanel'
import { RecipePanel } from '@/features/recipe/RecipePanel'
import { ReconcilePanel } from '@/features/reconcile/ReconcilePanel'
import { BatchRenamePanel } from '@/features/rename/BatchRenamePanel'
import { SidecarPanel } from '@/features/sidecar/SidecarPanel'
import { TransformPanel } from '@/features/transform/TransformPanel'
import { isTauriRuntime } from '@/lib/runtime'
import type { TaskOutcome } from '@/stores/taskQueue'
import type { FileSniffResult, TaskProgress, WorkbenchModule } from '@/types/toolkit'

export interface ModulePanelProps {
  module: WorkbenchModule
  filePath: string
  fileVersion?: number
  sniff: FileSniffResult | null
  droppedDir: string
  busy: boolean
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
}

/**
 * 业务面板路由：按模块 ID 选择对应 React 面板；挂载与保活由 Workbench 统一管理。
 */
export function ModulePanel({
  module,
  filePath,
  fileVersion = 0,
  sniff,
  droppedDir,
  busy,
  jumpTargetLine,
  jumpTargetSeq,
  onJumpToLine,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: ModulePanelProps) {
  const isBrowserPreview = !isTauriRuntime()
  const delimiter = sniff?.suggestedDelimiter ?? ','

  const panelCallbacks = {
    onTaskStart: (taskId: string, label: string, inputPath?: string | null) =>
      onTaskStart(module, taskId, label, inputPath),
    onTaskProgress: (taskId: string, progress: TaskProgress) =>
      onTaskProgress(module, taskId, progress),
    onTaskEnd: (taskId: string, outcome?: TaskOutcome) => onTaskEnd(module, taskId, outcome),
    onNotify: (kind: 'info' | 'error', message: string) => onNotify(kind, message, module),
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4">
      {module === 'inspect' && (
        <InspectPanel
          filePath={filePath}
          fileVersion={fileVersion}
          sniff={sniff}
          busy={busy}
          droppedDir={droppedDir}
          onJumpToLine={onJumpToLine}
          {...panelCallbacks}
        />
      )}

      {module === 'sidecar' && (
        <SidecarPanel
          filePath={filePath}
          fileVersion={fileVersion}
          busy={busy}
          droppedDir={droppedDir}
          {...panelCallbacks}
        />
      )}

      {module === 'explore' && (
        <ExplorePanel
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter}
          highlightLine={jumpTargetLine}
          highlightSeq={jumpTargetSeq}
          busy={busy}
          {...panelCallbacks}
        />
      )}

      {module === 'transform' && (
        <TransformPanel
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter}
          busy={busy}
          {...panelCallbacks}
        />
      )}

      {module === 'reconcile' && (
        <ReconcilePanel
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter}
          busy={busy}
          {...panelCallbacks}
        />
      )}

      {module === 'maskMock' && (
        <MaskMockPanel
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter}
          busy={busy}
          {...panelCallbacks}
        />
      )}

      {module === 'recipe' && (
        <RecipePanel
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter}
          busy={busy}
          {...panelCallbacks}
        />
      )}

      {module === 'logOps' && (
        <LogAnalyzerPanel
          filePath={filePath}
          fileVersion={fileVersion}
          busy={busy}
          onJumpToLine={onJumpToLine}
          {...panelCallbacks}
        />
      )}

      {module === 'rename' && (
        <BatchRenamePanel droppedDir={droppedDir} onNotify={panelCallbacks.onNotify} />
      )}

      {module === 'inspect' && isBrowserPreview && (
        <MockTaskDemo
          onTaskStart={onTaskStart}
          onTaskProgress={onTaskProgress}
          onTaskEnd={onTaskEnd}
          onNotify={onNotify}
        />
      )}
    </div>
  )
}
