import { useLayoutEffect, useRef, useState } from 'react'
import { Filter, Scissors } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, pickSavePath, revealInFolder } from '@/lib/ipc'
import { extractLogTrace, sliceLogByTime } from '@/lib/ipcOps'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type { LogLevel, LogTimeSliceReport, LogTraceExtractReport } from '@/types/ops'
import type { TaskProgress } from '@/types/toolkit'

const LOG_LEVELS: LogLevel[] = ['ERROR', 'WARN', 'INFO', 'DEBUG']

export interface LogSliceTraceTabsProps {
  tab: 'slice' | 'trace'
  filePath: string
  fileVersion?: number
  busy: boolean
  prefillStart?: string
  prefillEnd?: string
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** 大日志时间窗二分切片与 TraceId 多行事件链路提取。 */
export function LogSliceTraceTabs({
  tab,
  filePath,
  fileVersion = 0,
  busy,
  prefillStart,
  prefillEnd,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: LogSliceTraceTabsProps) {
  const [sliceStart, setSliceStart] = useState(prefillStart ?? '')
  const [sliceEnd, setSliceEnd] = useState(prefillEnd ?? '')
  const [sliceLinear, setSliceLinear] = useState(false)
  const [sliceReport, setSliceReport] = useState<LogTimeSliceReport | null>(null)
  const [traceKeywords, setTraceKeywords] = useState('')
  const [traceIgnoreCase, setTraceIgnoreCase] = useState(false)
  const [traceLevels, setTraceLevels] = useState<LogLevel[]>([])
  const [traceMaxEvents, setTraceMaxEvents] = useState(0)
  const [traceReport, setTraceReport] = useState<LogTraceExtractReport | null>(null)

  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setSliceStart('')
    setSliceEnd('')
    setSliceReport(null)
    setTraceReport(null)
  }
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)
  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
  }, [busy, filePath])

  const [previousPrefill, setPreviousPrefill] = useState<[string | undefined, string | undefined]>(
    () => [prefillStart, prefillEnd],
  )
  if (previousPrefill[0] !== prefillStart || previousPrefill[1] !== prefillEnd) {
    setPreviousPrefill([prefillStart, prefillEnd])
    if (prefillStart) setSliceStart(prefillStart)
    if (prefillEnd) setSliceEnd(prefillEnd)
  }

  function toggleLevel(level: LogLevel) {
    setTraceLevels((prev) =>
      prev.includes(level) ? prev.filter((item) => item !== level) : [...prev, level],
    )
  }

  async function runSlice() {
    if (!filePath || busy) return
    if (!sliceStart.trim() || !sliceEnd.trim()) {
      onNotify('error', '请填写起始与结束时间（例如 2026-12-26 02:10:00）')
      return
    }
    const requestPath = filePath
    const requestVersion = captureVersion()
    const startVal = sliceStart.trim()
    const endVal = sliceEnd.trim()
    const forceLinear = sliceLinear
    const out = await pickSavePath(deriveSiblingPath(requestPath, 'slice'))
    if (
      !out ||
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== requestPath ||
      busyRef.current
    ) {
      return
    }
    setSliceReport(null)
    const taskId = createTaskId('log_slice')
    onTaskStart(taskId, '正在定位时间窗并流式导出日志切片…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '日志切片未完成' }
    try {
      const result = await sliceLogByTime(
        taskId,
        requestPath,
        out,
        {
          startTime: startVal,
          endTime: endVal,
          forceLinear,
        },
        (progress) => onTaskProgress(taskId, progress),
      )
      const summary = `切片完成（${result.usedBinarySearch ? '二分查找命中' : '顺序扫描'}）：导出 ${result.matchedLines} 行（${formatBytes(result.outputBytes)}），耗时 ${result.elapsedMs}ms`
      outcome = { status: 'success', summary, outputPath: out }
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        setSliceReport(result)
        onNotify('info', summary)
      }
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runTraceExtract() {
    if (!filePath || busy) return
    const keywords = traceKeywords
      .split(/[,，\n]/)
      .map((part) => part.trim())
      .filter(Boolean)
    if (keywords.length === 0 && traceLevels.length === 0) {
      onNotify('error', '请输入至少一个 traceId / 关键词，或勾选目标日志级别')
      return
    }
    const requestPath = filePath
    const requestVersion = captureVersion()
    const ignoreCase = traceIgnoreCase
    const levels = [...traceLevels]
    const maxEvents = Math.max(0, traceMaxEvents)
    const out = await pickSavePath(deriveSiblingPath(requestPath, 'trace'))
    if (
      !out ||
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== requestPath ||
      busyRef.current
    ) {
      return
    }
    setTraceReport(null)
    const taskId = createTaskId('log_trace')
    onTaskStart(taskId, '正在按多行事件流式抽丝链路日志…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '链路抽丝未完成' }
    try {
      const result = await extractLogTrace(
        taskId,
        requestPath,
        out,
        {
          keywords,
          ignoreCase,
          levels,
          maxEvents,
        },
        (progress) => onTaskProgress(taskId, progress),
      )
      const summary = `提取完成：命中 ${result.matchedEvents} 条多行事件（${result.writtenLines} 行），耗时 ${result.elapsedMs}ms`
      outcome = { status: 'success', summary, outputPath: out }
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        setTraceReport(result)
        onNotify('info', summary)
      }
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  function revealOutput(path: string) {
    void revealInFolder(path).catch((error: unknown) => onNotify('error', String(error)))
  }

  if (tab === 'slice') {
    return (
      <section className="ot-card flex flex-col gap-3.5 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <h3 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              时间窗切片
            </h3>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              按起止时间二分定位大日志起止偏移，快速导出时间段切片
            </p>
          </div>
          <UiButton
            variant="primary"
            size="sm"
            disabled={!filePath || busy}
            title={!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined}
            onClick={() => void runSlice()}
          >
            <Scissors className="h-3.5 w-3.5" />
            导出切片
          </UiButton>
        </div>

        <div className="grid grid-cols-1 gap-3 text-xs @2xl:grid-cols-2">
          <label className="flex flex-col gap-1">
            <span className="text-[var(--muted-foreground)]">起始时间</span>
            <input
              value={sliceStart}
              onChange={(event) => setSliceStart(event.target.value)}
              type="text"
              placeholder="例如 2026-12-26 02:10:00"
              className="ot-input font-mono"
            />
          </label>
          <label className="flex flex-col gap-1">
            <span className="text-[var(--muted-foreground)]">结束时间（含）</span>
            <input
              value={sliceEnd}
              onChange={(event) => setSliceEnd(event.target.value)}
              type="text"
              placeholder="例如 2026-12-26 02:15:59"
              className="ot-input font-mono"
            />
          </label>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <label className="inline-flex cursor-pointer items-center gap-1.5 text-[var(--muted-foreground)]">
            <input
              type="checkbox"
              checked={sliceLinear}
              onChange={(event) => setSliceLinear(event.target.checked)}
              className="accent-[var(--primary)]"
            />
            <span>日志非严格时间有序时强制顺序扫描</span>
          </label>
          {sliceReport && (
            <div className="flex items-center gap-2 font-mono text-[11px] text-[var(--muted-foreground)] tabular">
              <span>
                {sliceReport.usedBinarySearch ? '二分命中' : '顺序扫描'} ·{' '}
                {sliceReport.matchedLines} 行（{formatBytes(sliceReport.outputBytes)}）·{' '}
                {sliceReport.elapsedMs}ms
              </span>
              <button
                type="button"
                className="cursor-pointer text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                onClick={() => revealOutput(sliceReport.outputPath)}
              >
                定位文件
              </button>
            </div>
          )}
        </div>
      </section>
    )
  }

  return (
    <section className="ot-card flex flex-col gap-3.5 p-4">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
        <div>
          <h3 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
            TraceId 链路提取
          </h3>
          <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            以多行日志事件为单位提取，任意行命中关键词即完整保留异常栈
          </p>
        </div>
        <UiButton
          variant="primary"
          size="sm"
          disabled={!filePath || busy}
          title={!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined}
          onClick={() => void runTraceExtract()}
        >
          <Filter className="h-3.5 w-3.5" />
          导出链路日志
        </UiButton>
      </div>

      <label className="flex flex-col gap-1 text-xs">
        <span className="text-[var(--muted-foreground)]">
          关键词（TraceId / JobInstanceId / 线程名，逗号分隔，OR 匹配）
        </span>
        <input
          value={traceKeywords}
          onChange={(event) => setTraceKeywords(event.target.value)}
          type="text"
          placeholder="例如 traceId=9f8a12, jobInstance=1024, worker-3"
          className="ot-input font-mono"
        />
      </label>

      <div className="flex flex-wrap items-center justify-between gap-3 text-xs">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-[var(--muted-foreground)]">级别过滤</span>
          {LOG_LEVELS.map((level) => (
            <button
              key={level}
              type="button"
              aria-pressed={traceLevels.includes(level)}
              className={`min-h-6 cursor-pointer rounded-md border px-2 py-0.5 font-mono text-[11px] transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                traceLevels.includes(level)
                  ? 'border-[var(--primary)]/40 bg-[var(--primary)]/12 text-[var(--primary)]'
                  : 'border-[var(--border)] text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
              }`}
              onClick={() => toggleLevel(level)}
            >
              {level}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap items-center gap-4">
          <label className="inline-flex cursor-pointer items-center gap-1.5 text-[var(--muted-foreground)]">
            <input
              type="checkbox"
              checked={traceIgnoreCase}
              onChange={(event) => setTraceIgnoreCase(event.target.checked)}
              className="accent-[var(--primary)]"
            />
            <span>忽略大小写</span>
          </label>
          <label className="inline-flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <span>最多事件数</span>
            <input
              type="number"
              min="0"
              value={traceMaxEvents}
              onChange={(event) => setTraceMaxEvents(Number(event.target.value) || 0)}
              placeholder="0 = 不限"
              className="ot-input h-7 w-24 font-mono tabular"
            />
          </label>
        </div>
      </div>

      {traceReport && (
        <div className="flex items-center justify-between rounded-lg bg-[var(--muted)]/50 px-3 py-2 font-mono text-[11px] text-[var(--muted-foreground)] tabular">
          <span>
            命中 {traceReport.matchedEvents} 条事件（{traceReport.writtenLines} 行）
          </span>
          <button
            type="button"
            className="cursor-pointer text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            onClick={() => revealOutput(traceReport.outputPath)}
          >
            定位文件
          </button>
        </div>
      )}
    </section>
  )
}
