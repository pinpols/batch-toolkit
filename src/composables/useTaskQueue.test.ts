import { describe, expect, it } from 'vitest'

import {
  buildTaskHistoryRecord,
  taskErrorOutcome,
  toInterruptedTaskSnapshots,
  useTaskQueue,
} from '@/composables/useTaskQueue'

describe('useTaskQueue', () => {
  it('supports concurrent tasks across different modules and isolates platform from sidecar', () => {
    const queue = useTaskQueue()

    expect(queue.startTask('inspect', 't-1', '流式结构预检', '/tmp/a.csv')).toBe(true)
    expect(queue.startTask('sidecar', 't-sidecar', '核验 .chk', '/tmp/a.csv')).toBe(true)
    expect(queue.startTask('platform', 't-upload', '平台分片直投', '/tmp/upload.csv')).toBe(true)

    expect(queue.hasRunningTasks.value).toBe(true)
    expect(queue.isModuleBusy('inspect')).toBe(true)
    expect(queue.isModuleBusy('sidecar')).toBe(true)
    expect(queue.isModuleBusy('platform')).toBe(true)
    expect(queue.isModuleBusy('transform')).toBe(false)
    expect(queue.runningTasks.value).toHaveLength(3)
    // 平台直投不应误点亮左侧导航中的 sidecar 模块
    expect(queue.runningModules.value.has('sidecar')).toBe(true)
    expect(queue.runningModules.value.size).toBe(2)

    expect(
      queue.updateProgress('inspect', 't-1', {
        bytesProcessed: 500,
        totalBytes: 1000,
        linesProcessed: 50,
        throughputMbS: 12.5,
        done: false,
      }),
    ).toBe(true)
    expect(queue.runningTasks.value.find((t) => t.id === 't-1')?.progress?.linesProcessed).toBe(50)

    const finishedPlatform = queue.endTask('platform', 't-upload')
    expect(finishedPlatform?.id).toBe('t-upload')
    expect(queue.isModuleBusy('platform')).toBe(false)
    expect(queue.isModuleBusy('sidecar')).toBe(true)

    const finishedInspect = queue.endTask('inspect', 't-1')
    expect(finishedInspect?.id).toBe('t-1')
    queue.endTask('sidecar', 't-sidecar')
    expect(queue.hasRunningTasks.value).toBe(false)
  })

  it('enforces slot + taskId identity checks to prevent stale tasks from overwriting, updating, or ending active tasks', () => {
    const queue = useTaskQueue()

    expect(queue.startTask('platform', 'upload-1', '上传任务 1', '/tmp/first.csv')).toBe(true)
    // 同槽位已有活跃任务时拒绝覆盖
    expect(queue.startTask('platform', 'upload-2', '上传任务 2', '/tmp/second.csv')).toBe(false)
    expect(queue.runningTasks.value[0].id).toBe('upload-1')

    // 错误 taskId 的进度与结束事件必须被忽略
    expect(
      queue.updateProgress('platform', 'upload-stale', {
        bytesProcessed: 999,
        totalBytes: 1000,
        linesProcessed: 10,
        throughputMbS: 5,
        done: false,
      }),
    ).toBe(false)
    expect(queue.runningTasks.value[0].progress).toBeNull()

    expect(queue.endTask('platform', 'upload-stale')).toBeNull()
    expect(queue.isModuleBusy('platform')).toBe(true)

    // 结束 task 1 后启动 task 2，再用 task 1 的迟到事件尝试更新/结束 task 2，必须全部被拦截
    expect(queue.endTask('platform', 'upload-1')?.id).toBe('upload-1')
    expect(queue.startTask('platform', 'upload-2', '上传任务 2', '/tmp/second.csv')).toBe(true)

    expect(
      queue.updateProgress('platform', 'upload-1', {
        bytesProcessed: 100,
        totalBytes: 100,
        linesProcessed: 1,
        throughputMbS: 1,
        done: true,
      }),
    ).toBe(false)
    expect(queue.endTask('platform', 'upload-1')).toBeNull()
    expect(queue.runningTasks.value[0].id).toBe('upload-2')
  })

  it('preserves immutable inputPath snapshots for interrupted recovery and task history', () => {
    const queue = useTaskQueue()
    queue.startTask('inspect', 't-a', '文件预检', '/tmp/file-A.csv')
    queue.startTask('platform', 't-p', '平台直投', '/tmp/file-B.csv')

    const snapshots = toInterruptedTaskSnapshots(queue.runningTasks.value)
    expect(snapshots).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ taskId: 't-a', module: 'inspect', filePath: '/tmp/file-A.csv' }),
        expect.objectContaining({ taskId: 't-p', module: 'platform', filePath: '/tmp/file-B.csv' }),
      ]),
    )

    const finished = queue.endTask('inspect', 't-a')!
    const history = buildTaskHistoryRecord(
      finished,
      { status: 'success', summary: '预检通过', outputPath: '/tmp/out.md' },
      undefined,
      finished.startedAt + 120,
    )
    expect(history.inputPath).toBe('/tmp/file-A.csv')
    expect(history.outputPath).toBe('/tmp/out.md')
    expect(history.module).toBe('inspect')
    expect(history.status).toBe('success')

    // 显式 error / cancelled 终态优先级高于空或过期的 fallbackNotice
    const failed = buildTaskHistoryRecord(
      finished,
      taskErrorOutcome(new Error('读取失败')),
      undefined,
      finished.startedAt + 200,
    )
    expect(failed.status).toBe('error')
    expect(failed.summary).toBe('读取失败')
    expect(failed.inputPath).toBe('/tmp/file-A.csv')

    const cancelled = buildTaskHistoryRecord(
      finished,
      taskErrorOutcome(new Error('任务已取消')),
      undefined,
      finished.startedAt + 250,
    )
    expect(cancelled.status).toBe('cancelled')
    expect(cancelled.summary).toBe('任务已取消')
  })
})
