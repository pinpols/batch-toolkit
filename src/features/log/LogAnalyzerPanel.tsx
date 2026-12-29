import { useLayoutEffect, useRef, useState } from 'react'
import { Copy, Download, Play } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { UiTabs } from '@/components/ui/UiTabs'
import { LogSliceTraceTabs } from '@/features/log/LogSliceTraceTabs'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, pickSavePath, writeTextFile } from '@/lib/ipc'
import { analyzeLogFile } from '@/lib/ipcOps'
import { formatLogAnalyzeReportMarkdown } from '@/lib/reportExport'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type { LogAnalyzeReport, LogMinuteBucket } from '@/types/ops'
import type { TaskProgress } from '@/types/toolkit'

type LogTab = 'analyze' | 'slice' | 'trace'

const LOG_TABS: ReadonlyArray<{ id: LogTab; label: string }> = [
  { id: 'analyze', label: '尖峰与异常聚合' },
  { id: 'slice', label: '时间窗二分切片' },
  { id: 'trace', label: 'TraceId 链路抽丝' },
]

export interface LogAnalyzerPanelProps {
  filePath: string
  fileVersion?: number
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onJumpToLine: (lineNumber: number) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** 运维大日志分析：单遍流式诊断、分钟级尖峰、异常栈聚合、时间窗切片与链路提取。 */
export function LogAnalyzerPanel({
  filePath,
  fileVersion = 0,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onJumpToLine,
  onNotify,
}: LogAnalyzerPanelProps) {
  const [activeTab, setActiveTab] = useState<LogTab>('analyze')
  const [topN, setTopN] = useState(20)
  const [reportState, setReportState] = useState<{
    reportSeq: number
    report: LogAnalyzeReport
  } | null>(null)
  const [expandedFp, setExpandedFp] = useState<string | null>(null)
  const [sliceStart, setSliceStart] = useState('')
  const [sliceEnd, setSliceEnd] = useState('')

  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setReportState(null)
    setExpandedFp(null)
    setSliceStart('')
    setSliceEnd('')
  }

  const analyzeSeqRef = useRef(0)
  const activeReportSeqRef = useRef(0)
  const filePathRef = useRef(filePath)

  useLayoutEffect(() => {
    filePathRef.current = filePath
    activeReportSeqRef.current = reportState?.reportSeq ?? 0
  }, [filePath, reportState])

  const report = reportState?.report ?? null

  const maxMinuteErrors = report
    ? Math.max(1, ...report.minuteBuckets.map((bucket) => bucket.errorCount))
    : 1
  const errorBuckets = report
    ? (() => {
        const withErrors = report.minuteBuckets.filter((bucket) => bucket.errorCount > 0)
        return withErrors.length > 0 ? withErrors.slice(0, 60) : report.minuteBuckets.slice(0, 60)
      })()
    : []

  function prefillSliceFromBucket(bucket: LogMinuteBucket) {
    setSliceStart(`${bucket.minute}:00`)
    setSliceEnd(`${bucket.minute}:59`)
    setActiveTab('slice')
    onNotify('info', `已预填时间窗 ${bucket.minute}:00 ~ ${bucket.minute}:59`)
  }

  async function copySnippet(text: string) {
    try {
      await navigator.clipboard.writeText(text)
      onNotify('info', '已复制异常堆栈样例')
    } catch {
      onNotify('error', '复制失败')
    }
  }

  async function exportLogReportMd() {
    if (!report || !reportState) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const targetReportSeq = reportState.reportSeq
    const targetReport = report
    const out = await pickSavePath(`${deriveSiblingPath(targetReport.path, 'log_report')}.md`)
    if (
      !out ||
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== requestPath ||
      activeReportSeqRef.current !== targetReportSeq
    ) {
      return
    }
    try {
      await writeTextFile(out, formatLogAnalyzeReportMarkdown(targetReport))
      onNotify('info', `已导出大日志诊断报告：${out}`)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  async function runAnalyze() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const seq = analyzeSeqRef.current + 1
    analyzeSeqRef.current = seq
    activeReportSeqRef.current = 0
    setReportState(null)
    setExpandedFp(null)
    const taskId = createTaskId('log_analyze')
    onTaskStart(taskId, '正在流式扫描大日志与聚合异常栈…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '日志诊断未完成' }
    try {
      const result = await analyzeLogFile(
        taskId,
        requestPath,
        { topN, maxBuckets: 1440 },
        (progress) => onTaskProgress(taskId, progress),
      )
      const summary = `日志诊断完成：${result.totalEvents} 条事件，ERROR ${result.errorEvents}，异常指纹 ${result.topErrors.length} 类`
      outcome = { status: 'success', summary }
      if (
        !isVersionCurrent(requestVersion) ||
        seq !== analyzeSeqRef.current ||
        filePathRef.current !== requestPath
      ) {
        return
      }
      setReportState({ reportSeq: seq, report: result })
      if (result.firstTimestamp) {
        setSliceStart((prev) => (prev ? prev : (result.firstTimestamp ?? '')))
      }
      if (result.lastTimestamp) {
        setSliceEnd((prev) => (prev ? prev : (result.lastTimestamp ?? '')))
      }
      onNotify('info', summary)
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (
        isVersionCurrent(requestVersion) &&
        seq === analyzeSeqRef.current &&
        filePathRef.current === requestPath
      ) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  return (
    <div className="flex flex-col gap-4">
      {/* 统一胶囊子页签 */}
      <UiTabs value={activeTab} items={LOG_TABS} onChange={setActiveTab} />

      {activeTab === 'analyze' ? (
        <>
          <section className="ot-card flex flex-wrap items-center justify-between gap-3 p-4">
            <div className="flex items-center gap-3 text-[12px]">
              <label className="flex items-center gap-1.5 text-[var(--muted-foreground)]">
                <span>异常指纹 TOP-N</span>
                <input
                  type="number"
                  min="5"
                  max="100"
                  value={topN}
                  onChange={(event) => setTopN(Number(event.target.value) || 0)}
                  className="ot-input h-7 w-20 font-mono tabular"
                />
              </label>
              {report && (
                <span className="font-mono text-[11px] text-[var(--muted-foreground)] tabular">
                  跨度 {report.firstTimestamp || '-'} → {report.lastTimestamp || '-'} ·{' '}
                  {report.elapsedMs}ms
                </span>
              )}
            </div>
            <div className="flex items-center gap-2">
              {report && (
                <UiButton variant="secondary" size="sm" onClick={() => void exportLogReportMd()}>
                  <Download className="h-3.5 w-3.5" />
                  导出报告 (.md)
                </UiButton>
              )}
              <UiButton
                variant="primary"
                size="sm"
                disabled={!filePath || busy}
                onClick={() => void runAnalyze()}
              >
                <Play className="h-3.5 w-3.5" />
                开始单遍流式诊断
              </UiButton>
            </div>
          </section>

          {!report && (
            <section className="ot-card grid grid-cols-1 gap-3 p-4 text-[12px] @2xl:grid-cols-3">
              <div className="ot-tile flex flex-col gap-1">
                <div className="font-medium text-[var(--foreground)]">1. 分钟级 ERROR 尖峰</div>
                <p className="text-[11px] text-[var(--muted-foreground)]">
                  单遍流式扫描统计每分钟 ERROR/WARN 数量，点击异常分钟一键预填时间窗切片。
                </p>
              </div>
              <div className="ot-tile flex flex-col gap-1">
                <div className="font-medium text-[var(--foreground)]">2. 多行异常栈 TOP-N</div>
                <p className="text-[11px] text-[var(--muted-foreground)]">
                  自动将 Java/Go/Python 跨行堆栈归并为异常指纹，支持展开完整堆栈与行号跳转。
                </p>
              </div>
              <div className="ot-tile flex flex-col gap-1">
                <div className="font-medium text-[var(--foreground)]">
                  3. 二分切片 &amp; 链路抽丝
                </div>
                <p className="text-[11px] text-[var(--muted-foreground)]">
                  几十 GB 有序日志 O(log N) 毫秒级切片，或按 TraceId 完整抽出关联多行事件。
                </p>
              </div>
            </section>
          )}

          {report && (
            <>
              <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-5">
                <div className="ot-card p-3">
                  <div className="text-[11px] text-[var(--muted-foreground)]">日志事件总数</div>
                  <div className="mt-1 font-mono text-[18px] font-semibold tabular">
                    {report.totalEvents.toLocaleString()}
                  </div>
                </div>
                <div className="ot-card p-3">
                  <div className="text-[11px] text-[var(--destructive)]">ERROR 事件</div>
                  <div className="mt-1 font-mono text-[18px] font-semibold text-[var(--destructive)] tabular">
                    {report.errorEvents.toLocaleString()}
                  </div>
                </div>
                <div className="ot-card p-3">
                  <div className="text-[11px] text-[var(--warning)]">WARN 事件</div>
                  <div className="mt-1 font-mono text-[18px] font-semibold text-[var(--warning)] tabular">
                    {report.warnEvents.toLocaleString()}
                  </div>
                </div>
                <div className="ot-card p-3">
                  <div className="text-[11px] text-[var(--muted-foreground)]">多行异常栈</div>
                  <div className="mt-1 font-mono text-[18px] font-semibold tabular">
                    {report.multilineEvents.toLocaleString()}
                  </div>
                </div>
                <div className="ot-card p-3">
                  <div className="text-[11px] text-[var(--muted-foreground)]">文件体积</div>
                  <div className="mt-1 font-mono text-[18px] font-semibold tabular">
                    {formatBytes(report.fileSizeBytes)}
                  </div>
                </div>
              </div>

              {/* 分钟级 ERROR 尖峰 */}
              {errorBuckets.length > 0 && (
                <section className="ot-card flex flex-col gap-2.5 p-4">
                  <div className="flex items-center justify-between">
                    <h3 className="text-[13px] font-semibold">
                      分钟级 ERROR 尖峰分布（点击分钟一键切片）
                    </h3>
                    <span className="text-[11px] text-[var(--muted-foreground)]">
                      展示前 {errorBuckets.length} 个活跃分钟
                    </span>
                  </div>
                  <div className="flex max-h-44 flex-col gap-1.5 overflow-y-auto pr-1">
                    {errorBuckets.map((bucket) => (
                      <button
                        key={bucket.minute}
                        type="button"
                        className="flex cursor-pointer items-center gap-3 rounded-md px-2 py-1 text-left text-[11px] transition hover:bg-[var(--muted)]/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                        onClick={() => prefillSliceFromBucket(bucket)}
                      >
                        <span className="w-32 shrink-0 font-mono text-[var(--muted-foreground)] tabular">
                          {bucket.minute}
                        </span>
                        <div className="h-2.5 flex-1 overflow-hidden rounded-full bg-[var(--muted)]">
                          <div
                            className="h-full rounded-full bg-[var(--destructive)] transition-all"
                            style={{
                              width: `${Math.max(3, (bucket.errorCount / maxMinuteErrors) * 100)}%`,
                            }}
                          />
                        </div>
                        <span className="w-24 shrink-0 text-right font-mono text-[var(--destructive)] tabular">
                          ERR {bucket.errorCount}
                        </span>
                        <span className="w-20 shrink-0 text-right font-mono text-[var(--warning)] tabular">
                          WRN {bucket.warnCount}
                        </span>
                      </button>
                    ))}
                  </div>
                </section>
              )}

              {/* TOP-N 异常指纹 */}
              <section className="ot-card flex flex-col gap-2.5 p-4">
                <h3 className="text-[13px] font-semibold">
                  多行异常栈指纹排行（TOP {report.topErrors.length}）
                </h3>
                {report.topErrors.length === 0 ? (
                  <div className="text-[12px] text-[var(--muted-foreground)]">
                    未检测到 ERROR 或异常堆栈事件。
                  </div>
                ) : (
                  <div className="flex flex-col gap-2">
                    {report.topErrors.map((cluster) => (
                      <div key={cluster.fingerprint} className="ot-tile flex flex-col gap-2 p-3">
                        <div className="flex items-start justify-between gap-2">
                          <button
                            type="button"
                            className="flex-1 cursor-pointer text-left font-mono text-[12px] font-medium text-[var(--foreground)] hover:text-[var(--primary)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                            onClick={() =>
                              setExpandedFp((prev) =>
                                prev === cluster.fingerprint ? null : cluster.fingerprint,
                              )
                            }
                          >
                            {cluster.fingerprint}
                          </button>
                          <div className="flex shrink-0 items-center gap-2">
                            <UiBadge tone="destructive">{cluster.count} 次</UiBadge>
                            <button
                              type="button"
                              className="cursor-pointer font-mono text-[11px] text-[var(--primary)] hover:underline tabular focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                              onClick={() => onJumpToLine(cluster.sampleLine)}
                            >
                              行 #{cluster.sampleLine}
                            </button>
                            <button
                              type="button"
                              className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded hover:bg-[var(--muted)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                              title="复制堆栈样例"
                              aria-label="复制堆栈样例"
                              onClick={() => void copySnippet(cluster.sampleSnippet)}
                            >
                              <Copy className="h-3.5 w-3.5 text-[var(--muted-foreground)]" />
                            </button>
                          </div>
                        </div>
                        <div className="font-mono text-[11px] text-[var(--muted-foreground)] tabular">
                          首现 {cluster.firstSeen} · 末现 {cluster.lastSeen}
                        </div>
                        {expandedFp === cluster.fingerprint && (
                          <pre className="max-h-56 overflow-auto rounded-md bg-[var(--background)] p-2.5 font-mono text-[11px] leading-relaxed text-[var(--foreground)]">
                            {cluster.sampleSnippet}
                          </pre>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </section>
            </>
          )}
        </>
      ) : (
        <LogSliceTraceTabs
          tab={activeTab}
          filePath={filePath}
          fileVersion={fileVersion}
          busy={busy}
          prefillStart={sliceStart}
          prefillEnd={sliceEnd}
          onTaskStart={onTaskStart}
          onTaskProgress={onTaskProgress}
          onTaskEnd={onTaskEnd}
          onNotify={onNotify}
        />
      )}
    </div>
  )
}
