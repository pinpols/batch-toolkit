import { beforeEach, describe, expect, it } from 'vitest'

import { selectRunningTasks, useTaskQueueStore } from '@/stores/taskQueue'

const progress = (
  bytesProcessed: number,
): {
  bytesProcessed: number
  totalBytes: number
  linesProcessed: number
  throughputMbS: number
  done: boolean
} => ({
  bytesProcessed,
  totalBytes: 1000,
  linesProcessed: Math.round(bytesProcessed / 10),
  throughputMbS: 12.5,
  done: bytesProcessed >= 1000,
})

describe('taskQueue store (React)', () => {
  beforeEach(() => {
    useTaskQueueStore.getState().reset()
  })

  it('runs tasks across modules concurrently and tracks progress independently', () => {
    const store = useTaskQueueStore.getState()
    store.startTask('inspect', 't-1', '流式结构预检')
    store.startTask('maskMock', 't-2', '仿真造数')

    expect(selectRunningTasks(useTaskQueueStore.getState().tasksByModule)).toHaveLength(2)
    expect(useTaskQueueStore.getState().tasksByModule.inspect?.id).toBe('t-1')
    expect(useTaskQueueStore.getState().tasksByModule.maskMock?.id).toBe('t-2')

    expect(store.updateProgress('inspect', 't-1', progress(500))).toBe(true)
    expect(useTaskQueueStore.getState().tasksByModule.inspect?.progress?.linesProcessed).toBe(50)
    expect(useTaskQueueStore.getState().tasksByModule.maskMock?.progress).toBeNull()

    const finished = useTaskQueueStore.getState().endTask('inspect', 't-1')
    expect(finished?.id).toBe('t-1')
    expect(useTaskQueueStore.getState().tasksByModule.inspect).toBeUndefined()
    expect(useTaskQueueStore.getState().tasksByModule.maskMock?.id).toBe('t-2')
  })

  it('ignores stale progress and end events from an older task id and refuses overwriting an occupied slot', () => {
    const store = useTaskQueueStore.getState()
    expect(store.startTask('inspect', 'new-task', '新任务', '/tmp/a.csv')).toBe(true)
    // 同槽位已有运行中任务时必须拒绝覆盖，保留原任务与 inputPath 快照
    expect(store.startTask('inspect', 'old-task', '旧任务', '/tmp/b.csv')).toBe(false)
    expect(useTaskQueueStore.getState().tasksByModule.inspect?.id).toBe('new-task')
    expect(useTaskQueueStore.getState().tasksByModule.inspect?.inputPath).toBe('/tmp/a.csv')

    expect(store.updateProgress('inspect', 'old-task', progress(900))).toBe(false)
    expect(useTaskQueueStore.getState().tasksByModule.inspect?.progress).toBeNull()

    expect(store.endTask('inspect', 'old-task')).toBeNull()
    expect(useTaskQueueStore.getState().tasksByModule.inspect?.id).toBe('new-task')

    expect(store.updateProgress('inspect', 'new-task', progress(300))).toBe(true)
    expect(useTaskQueueStore.getState().tasksByModule.inspect?.progress?.bytesProcessed).toBe(300)

    // 跨模块同 taskId 访问另一模块的陈旧回调也不能命中
    expect(store.endTask('maskMock', 'new-task')).toBeNull()
    expect(useTaskQueueStore.getState().tasksByModule.inspect?.id).toBe('new-task')

    expect(store.endTask('inspect', 'new-task')?.id).toBe('new-task')
    expect(useTaskQueueStore.getState().tasksByModule.inspect).toBeUndefined()
  })

  it('isolates platform upload slot from sidecar slot and retains per-task inputPath snapshot', () => {
    const store = useTaskQueueStore.getState()
    store.startTask('sidecar', 'chk-1', '生成 .chk', '/tmp/a.csv')
    store.startTask('platform', 'up-1', '平台分片直投（CH1）', '/tmp/b.csv')

    expect(selectRunningTasks(useTaskQueueStore.getState().tasksByModule)).toHaveLength(2)
    expect(useTaskQueueStore.getState().tasksByModule.sidecar?.inputPath).toBe('/tmp/a.csv')
    expect(useTaskQueueStore.getState().tasksByModule.platform?.inputPath).toBe('/tmp/b.csv')

    const finishedUpload = useTaskQueueStore.getState().endTask('platform', 'up-1')
    expect(finishedUpload?.id).toBe('up-1')
    expect(finishedUpload?.inputPath).toBe('/tmp/b.csv')
    // 平台上传结束绝不影响正在运行的 sidecar 任务
    expect(useTaskQueueStore.getState().tasksByModule.sidecar?.id).toBe('chk-1')
    expect(useTaskQueueStore.getState().tasksByModule.sidecar?.inputPath).toBe('/tmp/a.csv')
  })
})
