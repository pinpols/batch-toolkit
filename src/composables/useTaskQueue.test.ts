import { describe, expect, it } from 'vitest'

import { useTaskQueue } from '@/composables/useTaskQueue'

describe('useTaskQueue', () => {
  it('supports concurrent tasks across different modules independently', () => {
    const queue = useTaskQueue()

    queue.startTask('inspect', 't-1', '流式结构预检')
    queue.startTask('maskMock', 't-2', '仿真造数')

    expect(queue.hasRunningTasks.value).toBe(true)
    expect(queue.isModuleBusy('inspect')).toBe(true)
    expect(queue.isModuleBusy('maskMock')).toBe(true)
    expect(queue.isModuleBusy('transform')).toBe(false)
    expect(queue.runningTasks.value).toHaveLength(2)

    queue.updateProgress('inspect', {
      bytesProcessed: 500,
      totalBytes: 1000,
      linesProcessed: 50,
      throughputMbS: 12.5,
      done: false,
    })
    expect(queue.runningTasks.value.find((t) => t.id === 't-1')?.progress?.linesProcessed).toBe(50)

    const finished = queue.endTask('inspect')
    expect(finished?.id).toBe('t-1')
    expect(queue.isModuleBusy('inspect')).toBe(false)
    expect(queue.isModuleBusy('maskMock')).toBe(true)
    expect(queue.runningTasks.value).toHaveLength(1)

    queue.endTask('maskMock')
    expect(queue.hasRunningTasks.value).toBe(false)
  })
})
