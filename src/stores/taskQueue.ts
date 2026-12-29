import { useMemo } from 'react'
import { create } from 'zustand'

import type { TaskProgress, WorkbenchModule } from '@/types/toolkit'

/** 独立任务槽位：9 个工作台模块 + 独立平台传输槽位，防止平台分片直投与 .chk 清单验签任务冲突。 */
export type TaskSlot = WorkbenchModule | 'platform'

/** 显式任务结束结果：与界面提示解耦，即使切换文件抑制了过期提示，任务历史仍记录真实执行状态。 */
export interface TaskOutcome {
  status: 'success' | 'error' | 'cancelled'
  summary?: string
  outputPath?: string | null
}

export function taskOutcomeFromError(error: unknown): TaskOutcome {
  const message = error instanceof Error ? error.message : String(error)
  return {
    status: message.includes('取消') ? 'cancelled' : 'error',
    summary: message,
  }
}

export interface RunningTask {
  id: string
  module: TaskSlot
  label: string
  inputPath: string | null
  progress: TaskProgress | null
  startedAt: number
}

interface TaskQueueState {
  tasksByModule: Partial<Record<TaskSlot, RunningTask>>
  startTask: (module: TaskSlot, id: string, label: string, inputPath?: string | null) => boolean
  updateProgress: (module: TaskSlot, taskId: string, progress: TaskProgress) => boolean
  endTask: (module: TaskSlot, taskId: string) => RunningTask | null
  reset: () => void
}

/**
 * 单实例并发任务队列：按槽位隔离运行态并在启动时固定输入路径快照，
 * 所有进度与结束事件必须携带 module + taskId，旧任务迟到的事件会被忽略。
 */
export const useTaskQueueStore = create<TaskQueueState>((set, get) => ({
  tasksByModule: {},
  startTask: (module, id, label, inputPath = null) => {
    if (get().tasksByModule[module]) return false
    set((state) => ({
      tasksByModule: {
        ...state.tasksByModule,
        [module]: {
          id,
          module,
          label,
          inputPath: inputPath || null,
          progress: null,
          startedAt: Date.now(),
        },
      },
    }))
    return true
  },
  updateProgress: (module, taskId, progress) => {
    const current = get().tasksByModule[module]
    if (!current || current.id !== taskId) return false
    set((state) => ({
      tasksByModule: {
        ...state.tasksByModule,
        [module]: { ...current, progress },
      },
    }))
    return true
  },
  endTask: (module, taskId) => {
    const finished = get().tasksByModule[module]
    if (!finished || finished.id !== taskId) return null
    set((state) => {
      const next = { ...state.tasksByModule }
      delete next[module]
      return { tasksByModule: next }
    })
    return finished
  },
  reset: () => set({ tasksByModule: {} }),
}))

export function selectRunningTasks(tasksByModule: TaskQueueState['tasksByModule']): RunningTask[] {
  return Object.values(tasksByModule)
    .filter((task): task is RunningTask => Boolean(task))
    .sort((a, b) => a.startedAt - b.startedAt)
}

export function useRunningTasks(): RunningTask[] {
  const tasksByModule = useTaskQueueStore((state) => state.tasksByModule)
  return useMemo(() => selectRunningTasks(tasksByModule), [tasksByModule])
}

export function useRunningModules(): Set<WorkbenchModule> {
  const tasks = useRunningTasks()
  return useMemo(
    () =>
      new Set(
        tasks
          .map((task) => task.module)
          .filter((slot): slot is WorkbenchModule => slot !== 'platform'),
      ),
    [tasks],
  )
}

export function useHasRunningTasks(): boolean {
  const tasksByModule = useTaskQueueStore((state) => state.tasksByModule)
  return useMemo(() => selectRunningTasks(tasksByModule).length > 0, [tasksByModule])
}

export function useIsModuleBusy(module: TaskSlot): boolean {
  return useTaskQueueStore((state) => Boolean(state.tasksByModule[module]))
}
