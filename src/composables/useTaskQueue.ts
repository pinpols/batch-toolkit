import { computed, ref } from 'vue'

import type { TaskProgress, WorkbenchModule } from '@/types/toolkit'

export interface RunningTask {
  id: string
  module: WorkbenchModule
  label: string
  progress: TaskProgress | null
  startedAt: number
}

/**
 * 多菜单并发任务队列：按功能模块隔离运行态，支持不同菜单页同时执行后台任务、独立展示进度与取消。
 */
export function useTaskQueue() {
  const tasksByModule = ref<Partial<Record<WorkbenchModule, RunningTask>>>({})

  const runningTasks = computed<RunningTask[]>(() =>
    Object.values(tasksByModule.value)
      .filter((t): t is RunningTask => Boolean(t))
      .sort((a, b) => a.startedAt - b.startedAt),
  )

  const runningModules = computed<Set<WorkbenchModule>>(
    () => new Set(runningTasks.value.map((t) => t.module)),
  )

  const hasRunningTasks = computed(() => runningTasks.value.length > 0)

  function isModuleBusy(module: WorkbenchModule): boolean {
    return Boolean(tasksByModule.value[module])
  }

  function startTask(module: WorkbenchModule, id: string, label: string) {
    tasksByModule.value = {
      ...tasksByModule.value,
      [module]: {
        id,
        module,
        label,
        progress: null,
        startedAt: Date.now(),
      },
    }
  }

  function updateProgress(module: WorkbenchModule, progress: TaskProgress) {
    const current = tasksByModule.value[module]
    if (!current) return
    tasksByModule.value = {
      ...tasksByModule.value,
      [module]: {
        ...current,
        progress,
      },
    }
  }

  function endTask(module: WorkbenchModule): RunningTask | null {
    const finished = tasksByModule.value[module] ?? null
    if (!finished) return null
    const next = { ...tasksByModule.value }
    delete next[module]
    tasksByModule.value = next
    return finished
  }

  return {
    runningTasks,
    runningModules,
    hasRunningTasks,
    isModuleBusy,
    startTask,
    updateProgress,
    endTask,
  }
}
