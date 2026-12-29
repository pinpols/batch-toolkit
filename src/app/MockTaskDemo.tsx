import { useEffect, useRef, useState } from 'react'
import { FlaskConical, Play, Square } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'
import { cancelTask, createTaskId, inspectFile, maskFile } from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type { TaskProgress, WorkbenchModule } from '@/types/toolkit'

export interface MockTaskDemoProps {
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
 * M1 浏览器预览演示：用模拟 IPC 启动两个交错上报的任务，支持单独取消其中一个，
 * 用于在 M2 接入真实业务面板前验证并发队列、进度条、取消与历史记录链路。
 */
export function MockTaskDemo({
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: MockTaskDemoProps) {
  const [runningA, setRunningA] = useState(false)
  const [runningB, setRunningB] = useState(false)
  const taskAIdRef = useRef<string | null>(null)
  const taskBIdRef = useRef<string | null>(null)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
      if (taskAIdRef.current) void cancelTask(taskAIdRef.current)
      if (taskBIdRef.current) void cancelTask(taskBIdRef.current)
      taskAIdRef.current = null
      taskBIdRef.current = null
    }
  }, [])

  async function startBoth() {
    if (runningA || runningB) return
    const idA = createTaskId('inspect-demo')
    const idB = createTaskId('mask-demo')
    taskAIdRef.current = idA
    taskBIdRef.current = idB
    setRunningA(true)
    setRunningB(true)

    onTaskStart('inspect', idA, '正在流式预检大文件（模拟任务 A）…')
    onTaskStart('maskMock', idB, '正在流式执行多列脱敏（模拟任务 B）…')

    let outcomeA: TaskOutcome = { status: 'error', summary: '模拟任务 A 未完成' }
    void inspectFile(
      idA,
      '/mock/orders-a.csv',
      {
        delimiter: ',',
        csvQuoted: true,
        fixedByteWidth: null,
        maxIssues: 50,
        skipHeaderLines: 0,
        skipFooterLines: 0,
      },
      (progress) => onTaskProgress('inspect', idA, progress),
    )
      .then((report) => {
        const summary = `模拟预检完成：共 ${report.lineCount.toLocaleString()} 行 → /mock/out/orders-a.csv`
        outcomeA = { status: 'success', summary, outputPath: '/mock/out/orders-a.csv' }
        onNotify('info', summary, 'inspect')
      })
      .catch((error: unknown) => {
        outcomeA = taskOutcomeFromError(error)
        onNotify('error', String(error), 'inspect')
      })
      .finally(() => {
        onTaskEnd('inspect', idA, outcomeA)
        if (taskAIdRef.current === idA) taskAIdRef.current = null
        if (mountedRef.current) setRunningA(false)
      })

    let outcomeB: TaskOutcome = { status: 'error', summary: '模拟任务 B 未完成' }
    void maskFile(
      idB,
      '/mock/orders-b.csv',
      {
        outputPath: '/mock/out/orders-b-masked.csv',
        delimiter: ',',
        csvQuoted: true,
        hasHeader: true,
        rules: [{ columnIndex: 1, strategy: 'PHONE' }],
        generateChk: false,
      },
      (progress) => onTaskProgress('maskMock', idB, progress),
    )
      .then(() => {
        const summary = '模拟脱敏完成 → /mock/out/orders-b-masked.csv'
        outcomeB = { status: 'success', summary, outputPath: '/mock/out/orders-b-masked.csv' }
        onNotify('info', summary, 'maskMock')
      })
      .catch((error: unknown) => {
        outcomeB = taskOutcomeFromError(error)
        onNotify('error', String(error), 'maskMock')
      })
      .finally(() => {
        onTaskEnd('maskMock', idB, outcomeB)
        if (taskBIdRef.current === idB) taskBIdRef.current = null
        if (mountedRef.current) setRunningB(false)
      })
  }

  function cancelOne(taskId: string | null) {
    if (!taskId) return
    void cancelTask(taskId)
  }

  return (
    <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 text-xs font-semibold text-[var(--foreground)]">
          <FlaskConical className="h-4 w-4 text-[var(--primary)]" />
          <span>M1 并发任务演示（模拟 IPC）</span>
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <UiButton
            size="sm"
            variant="primary"
            disabled={runningA || runningB}
            onClick={() => void startBoth()}
          >
            <Play className="h-3.5 w-3.5" /> 启动两个交错任务
          </UiButton>
          {runningA && (
            <UiButton size="sm" variant="destructive" onClick={() => cancelOne(taskAIdRef.current)}>
              <Square className="h-3.5 w-3.5" /> 取消任务 A
            </UiButton>
          )}
          {runningB && (
            <UiButton size="sm" variant="destructive" onClick={() => cancelOne(taskBIdRef.current)}>
              <Square className="h-3.5 w-3.5" /> 取消任务 B
            </UiButton>
          )}
        </div>
      </div>
      <p className="mt-2 text-xs leading-relaxed text-[var(--muted-foreground)]">
        同时启动「文件预检」与「脱敏造数」两个模拟任务，交替上报进度；取消其中一个后，另一个仍正常完成并写入任务历史。
      </p>
    </section>
  )
}
