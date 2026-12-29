import { useCallback, useState } from 'react'
import type { MutableRefObject } from 'react'

import { extractOutputPath, MODULE_TITLES } from '@/hooks/useWorkbenchPrefs'
import { appendTaskHistory, cancelTask, syncActiveTasks } from '@/lib/ipc'
import {
  selectRunningTasks,
  type TaskOutcome,
  type TaskSlot,
  useTaskQueueStore,
} from '@/stores/taskQueue'
import type { TaskProgress, WorkbenchModule } from '@/types/toolkit'

interface ModuleNoticeRecord {
  kind: 'info' | 'error'
  message: string
  revealPath?: string
}

interface UseTaskLifecycleParams {
  activeModuleRef: MutableRefObject<WorkbenchModule>
  filePathRef: MutableRefObject<string>
  dismissNotice: () => void
  clearLastModuleNotice: (slot: TaskSlot) => void
  getLastModuleNotice: (slot: TaskSlot) => ModuleNoticeRecord | undefined
  notify: (kind: 'info' | 'error', message: string, slot?: TaskSlot) => void
}

/**
 * 工作台任务生命周期总控：
 * - 启动瞬间锁定 `inputPath` 快照，同步至异常中断恢复文件；
 * - 结束时优先采信显式 `TaskOutcome`，与界面过期提示抑制彻底解耦；
 * - 仅在任务真正成功时才向非活跃模块弹出「已完成」提示。
 */
export function useTaskLifecycle({
  activeModuleRef,
  filePathRef,
  dismissNotice,
  clearLastModuleNotice,
  getLastModuleNotice,
  notify,
}: UseTaskLifecycleParams) {
  const [historyVersion, setHistoryVersion] = useState(0)

  const syncRecoverySnapshot = useCallback(() => {
    const tasks = selectRunningTasks(useTaskQueueStore.getState().tasksByModule)
    void syncActiveTasks(
      tasks.map((task) => ({
        taskId: task.id,
        module: task.module,
        label: task.label,
        filePath: task.inputPath,
        startedAtMs: task.startedAt,
      })),
    )
  }, [])

  const handleTaskStart = useCallback(
    (slot: TaskSlot, taskId: string, label: string, inputPath?: string | null): boolean => {
      const inputSnapshot = inputPath !== undefined ? inputPath : filePathRef.current || null
      const started = useTaskQueueStore.getState().startTask(slot, taskId, label, inputSnapshot)
      if (!started) return false
      clearLastModuleNotice(slot)
      dismissNotice()
      syncRecoverySnapshot()
      return true
    },
    [clearLastModuleNotice, dismissNotice, filePathRef, syncRecoverySnapshot],
  )

  const handleTaskProgress = useCallback(
    (slot: TaskSlot, taskId: string, progress: TaskProgress) => {
      useTaskQueueStore.getState().updateProgress(slot, taskId, progress)
    },
    [],
  )

  const handleTaskEnd = useCallback(
    (slot: TaskSlot, taskId: string, outcome?: TaskOutcome) => {
      const finished = useTaskQueueStore.getState().endTask(slot, taskId)
      syncRecoverySnapshot()
      if (!finished) return
      const last = getLastModuleNotice(slot)
      const fallbackCancelled = last?.kind === 'error' && last.message.includes('取消')
      const status =
        outcome?.status ??
        (fallbackCancelled ? 'cancelled' : last?.kind === 'error' ? 'error' : 'success')
      const summary = outcome?.summary ?? last?.message ?? `${finished.label}已完成`
      const outputPath =
        outcome?.outputPath !== undefined
          ? outcome.outputPath
          : status === 'success'
            ? (extractOutputPath(summary) ?? last?.revealPath ?? null)
            : null
      void appendTaskHistory({
        id: finished.id,
        timestampMs: Date.now(),
        module: slot,
        label: finished.label,
        status,
        inputPath: finished.inputPath,
        outputPath,
        durationMs: Math.max(0, Date.now() - finished.startedAt),
        summary,
      }).finally(() => {
        setHistoryVersion((version) => version + 1)
      })
      if (status !== 'success') return
      if (slot === 'platform') {
        notify('info', `「OtterFlow 平台」${finished.label}已完成`, 'platform')
      } else if (activeModuleRef.current !== slot) {
        notify('info', `「${MODULE_TITLES[slot]}」${finished.label}已完成`, slot)
      }
    },
    [activeModuleRef, getLastModuleNotice, notify, syncRecoverySnapshot],
  )

  const handleCancelTask = useCallback(
    (taskId: string) => {
      void cancelTask(taskId).catch((error: unknown) => notify('error', String(error)))
    },
    [notify],
  )

  return {
    historyVersion,
    handleTaskStart,
    handleTaskProgress,
    handleTaskEnd,
    handleCancelTask,
  }
}
