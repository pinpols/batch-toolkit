import { computed, ref } from 'vue'

import { extractOutputPath } from '@/composables/useWorkbenchPrefs'
import type {
  InterruptedTask,
  TaskHistoryRecord,
  TaskOutcome,
  TaskProgress,
  TaskSlot,
  WorkbenchModule,
} from '@/types/toolkit'

export interface RunningTask {
  readonly id: string
  readonly module: TaskSlot
  readonly label: string
  /** 任务启动时刻锁定的不可变输入路径快照，防止运行期间切文件污染历史与恢复记录 */
  readonly inputPath: string | null
  progress: TaskProgress | null
  readonly startedAt: number
}

export function taskErrorOutcome(err: unknown): TaskOutcome {
  const message = err instanceof Error ? err.message : String(err)
  return message.includes('取消') ? { status: 'cancelled', message } : { status: 'error', message }
}

export function toInterruptedTaskSnapshots(tasks: RunningTask[]): InterruptedTask[] {
  return tasks.map((t) => ({
    taskId: t.id,
    module: t.module,
    label: t.label,
    filePath: t.inputPath,
    startedAtMs: t.startedAt,
  }))
}

export function buildTaskHistoryRecord(
  finished: RunningTask,
  outcome?: TaskOutcome,
  fallbackNotice?: { kind: 'info' | 'error'; message: string; revealPath?: string },
  nowMs = Date.now(),
): TaskHistoryRecord {
  const durationMs = Math.max(0, nowMs - finished.startedAt)
  if (outcome) {
    if (outcome.status === 'error') {
      return {
        id: finished.id,
        timestampMs: nowMs,
        module: finished.module,
        label: finished.label,
        status: 'error',
        inputPath: finished.inputPath,
        outputPath: null,
        durationMs,
        summary: outcome.message,
      }
    }
    if (outcome.status === 'cancelled') {
      return {
        id: finished.id,
        timestampMs: nowMs,
        module: finished.module,
        label: finished.label,
        status: 'cancelled',
        inputPath: finished.inputPath,
        outputPath: null,
        durationMs,
        summary: outcome.message ?? `${finished.label}已取消`,
      }
    }
    const summary = outcome.summary ?? `${finished.label}已完成`
    return {
      id: finished.id,
      timestampMs: nowMs,
      module: finished.module,
      label: finished.label,
      status: 'success',
      inputPath: finished.inputPath,
      outputPath: outcome.outputPath ?? extractOutputPath(summary) ?? null,
      durationMs,
      summary,
    }
  }
  const isCancelled = fallbackNotice?.kind === 'error' && fallbackNotice.message.includes('取消')
  const status = isCancelled ? 'cancelled' : fallbackNotice?.kind === 'error' ? 'error' : 'success'
  return {
    id: finished.id,
    timestampMs: nowMs,
    module: finished.module,
    label: finished.label,
    status,
    inputPath: finished.inputPath,
    outputPath: fallbackNotice?.revealPath ?? null,
    durationMs,
    summary: fallbackNotice?.message ?? `${finished.label}已完成`,
  }
}

/**
 * 多槽位并发任务队列：按槽位（9 个业务模块 + 独立 platform 上传槽位）隔离运行态，
 * 并严格执行 module + taskId 身份校验，防止旧任务覆盖、刷新或提前结束新任务。
 */
export function useTaskQueue() {
  const tasksBySlot = ref<Partial<Record<TaskSlot, RunningTask>>>({})

  const runningTasks = computed<RunningTask[]>(() =>
    Object.values(tasksBySlot.value)
      .filter((t): t is RunningTask => Boolean(t))
      .sort((a, b) => a.startedAt - b.startedAt),
  )

  const runningModules = computed<Set<WorkbenchModule>>(
    () =>
      new Set(
        runningTasks.value
          .map((t) => t.module)
          .filter((slot): slot is WorkbenchModule => slot !== 'platform'),
      ),
  )

  const hasRunningTasks = computed(() => runningTasks.value.length > 0)

  function isModuleBusy(slot: TaskSlot): boolean {
    return Boolean(tasksBySlot.value[slot])
  }

  function startTask(
    slot: TaskSlot,
    id: string,
    label: string,
    inputPath: string | null = null,
  ): boolean {
    if (tasksBySlot.value[slot]) {
      return false
    }
    tasksBySlot.value = {
      ...tasksBySlot.value,
      [slot]: {
        id,
        module: slot,
        label,
        inputPath: inputPath || null,
        progress: null,
        startedAt: Date.now(),
      },
    }
    return true
  }

  function updateProgress(slot: TaskSlot, taskId: string, progress: TaskProgress): boolean {
    const current = tasksBySlot.value[slot]
    if (!current || current.id !== taskId) return false
    tasksBySlot.value = {
      ...tasksBySlot.value,
      [slot]: {
        ...current,
        progress,
      },
    }
    return true
  }

  function endTask(slot: TaskSlot, taskId: string): RunningTask | null {
    const current = tasksBySlot.value[slot]
    if (!current || current.id !== taskId) return null
    const next = { ...tasksBySlot.value }
    delete next[slot]
    tasksBySlot.value = next
    return current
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
