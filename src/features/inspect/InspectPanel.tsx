import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { FileArchive, FileJson2 } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'
import { UiTabs } from '@/components/ui/UiTabs'
import { InspectBasicTab } from '@/features/inspect/InspectBasicTab'
import { InspectExtraTabs } from '@/features/inspect/InspectExtraTabs'
import type { InspectTaskCallbacks } from '@/features/inspect/types'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { buildInspectMarkdownReport, formatDuration } from '@/lib/format'
import {
  createTaskId,
  inspectFile,
  inspectGzip,
  inspectJsonl,
  pickSavePath,
  validateRules,
  writeTextFile,
} from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type {
  FileInspectReport,
  FileSniffResult,
  GzipInspectReport,
  JsonlInspectReport,
  RulesValidateReport,
} from '@/types/toolkit'

export interface InspectPanelProps extends InspectTaskCallbacks {
  filePath: string
  fileVersion?: number
  sniff: FileSniffResult | null
  busy: boolean
  droppedDir?: string
  onJumpToLine: (lineNumber: number) => void
}

type SubTab = 'basic' | 'schema' | 'profile' | 'directory'

const INSPECT_TABS: ReadonlyArray<{ id: SubTab; label: string }> = [
  { id: 'basic', label: '结构预检' },
  { id: 'schema', label: '契约尾标' },
  { id: 'profile', label: '列级画像' },
  { id: 'directory', label: '目录巡检' },
]

/** 文件预检主面板：结构体检、异常行跳转、报告导出、规则契约、列画像与目录巡检。 */
export function InspectPanel({
  filePath,
  fileVersion = 0,
  sniff,
  busy,
  droppedDir,
  onJumpToLine,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: InspectPanelProps) {
  const [delimiter, setDelimiter] = useState(',')
  const [csvQuoted, setCsvQuoted] = useState(true)
  const [fixedWidth, setFixedWidth] = useState('')
  const [skipHeader, setSkipHeader] = useState(0)
  const [skipFooter, setSkipFooter] = useState(0)
  const [reportState, setReportState] = useState<{
    reportSeq: number
    report: FileInspectReport
  } | null>(null)
  const [copiedSha, setCopiedSha] = useState(false)
  const [activeSubTab, setActiveSubTab] = useState<SubTab>(() =>
    droppedDir ? 'directory' : 'basic',
  )
  const [gzipReport, setGzipReport] = useState<GzipInspectReport | null>(null)
  const [jsonlReport, setJsonlReport] = useState<JsonlInspectReport | null>(null)
  const [amountCol, setAmountCol] = useState('')
  const [expectedCount, setExpectedCount] = useState('')
  const [expectedSum, setExpectedSum] = useState('')
  const [rulesReport, setRulesReport] = useState<RulesValidateReport | null>(null)

  const [sniffState, setSniffState] = useState<{ sniff: FileSniffResult | null; rev: number }>(
    () => ({ sniff, rev: 0 }),
  )
  const sniffRev = sniffState.sniff === sniff ? sniffState.rev : sniffState.rev + 1
  if (sniffState.sniff !== sniff) {
    setSniffState({ sniff, rev: sniffState.rev + 1 })
    if (sniff?.suggestedDelimiter) {
      setDelimiter(sniff.suggestedDelimiter)
      setFixedWidth('')
    } else if (sniff?.suggestedFixedByteWidth) {
      setDelimiter('')
      setFixedWidth(String(sniff.suggestedFixedByteWidth))
    }
  }

  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    `${buildFileScopeKey(filePath, fileVersion)}:${sniffRev}`,
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    // 文件路径、文件版本或 sniff 元数据任一变化时立即清空旧报告，避免 A -> B -> A 往返复活
    setReportState(null)
    setGzipReport(null)
    setJsonlReport(null)
    setRulesReport(null)
  }

  const [prevDroppedDir, setPrevDroppedDir] = useState(droppedDir)
  if (prevDroppedDir !== droppedDir) {
    setPrevDroppedDir(droppedDir)
    if (droppedDir) setActiveSubTab('directory')
  }

  const inspectSeqRef = useRef(0)
  const gzipSeqRef = useRef(0)
  const jsonlSeqRef = useRef(0)
  const rulesSeqRef = useRef(0)
  const activeReportSeqRef = useRef(0)
  const snapshotRef = useRef({ filePath, sniff })
  const autoSniffRef = useRef<FileSniffResult | null>(null)
  const copiedTimerRef = useRef<number | null>(null)

  useLayoutEffect(() => {
    snapshotRef.current = { filePath, sniff }
    activeReportSeqRef.current = reportState?.reportSeq ?? 0
  }, [filePath, reportState, sniff])

  useEffect(
    () => () => {
      if (copiedTimerRef.current !== null) window.clearTimeout(copiedTimerRef.current)
    },
    [],
  )

  const isGzipFile = filePath.toLowerCase().endsWith('.gz')
  const isJsonlFile = (() => {
    const lower = filePath.toLowerCase()
    return lower.endsWith('.jsonl') || lower.endsWith('.ndjson')
  })()

  const report = reportState?.report ?? null

  const runInspect = useCallback(() => {
    if (!filePath || busy) return
    const requestFilePath = filePath
    const requestSniff = sniff
    const requestVersion = captureVersion()
    const seq = inspectSeqRef.current + 1
    inspectSeqRef.current = seq
    activeReportSeqRef.current = 0
    setReportState(null)
    const taskId = createTaskId('inspect')
    onTaskStart(taskId, '正在流式预检大文件…', requestFilePath)
    let outcome: TaskOutcome = { status: 'error', summary: '预检未完成' }
    const parsedFixedWidth = fixedWidth.trim() ? Number(fixedWidth.trim()) : null
    inspectFile(
      taskId,
      requestFilePath,
      {
        delimiter: delimiter ? delimiter[0] : null,
        csvQuoted,
        fixedByteWidth: parsedFixedWidth && parsedFixedWidth > 0 ? parsedFixedWidth : null,
        maxIssues: 50,
        skipHeaderLines: Math.max(0, Number(skipHeader) || 0),
        skipFooterLines: Math.max(0, Number(skipFooter) || 0),
      },
      (progress) => onTaskProgress(taskId, progress),
    )
      .then((result) => {
        const summary = result.healthy
          ? `预检通过：共 ${result.lineCount.toLocaleString()} 行，耗时 ${formatDuration(result.elapsedMs)}`
          : `预检完成：发现 ${result.invalidUtf8Lines + result.formatMismatchLines} 处异常`
        outcome = { status: 'success', summary }
        const snapshot = snapshotRef.current
        if (
          !isVersionCurrent(requestVersion) ||
          seq !== inspectSeqRef.current ||
          snapshot.filePath !== requestFilePath ||
          snapshot.sniff !== requestSniff
        ) {
          return
        }
        setReportState({ reportSeq: seq, report: result })
        onNotify('info', summary)
      })
      .catch((error: unknown) => {
        outcome = taskOutcomeFromError(error)
        if (!isVersionCurrent(requestVersion) || seq !== inspectSeqRef.current) return
        onNotify('error', String(error))
      })
      .finally(() => {
        onTaskEnd(taskId, outcome)
      })
  }, [
    busy,
    captureVersion,
    csvQuoted,
    delimiter,
    filePath,
    fixedWidth,
    isVersionCurrent,
    onNotify,
    onTaskEnd,
    onTaskProgress,
    onTaskStart,
    skipFooter,
    skipHeader,
    sniff,
  ])

  useEffect(() => {
    // 必须先确认未处于忙碌状态再更新去重标记，避免忙碌期切换小文件后被静默吞掉自动预检
    if (!sniff || !filePath || busy) return
    // 小文件（<= 20 MB）选中后自动执行预检，大文件交由用户手动确认后再扫描
    if (sniff.isChkFile || sniff.byteSize > 20 * 1024 * 1024) return
    if (autoSniffRef.current === sniff) return
    autoSniffRef.current = sniff
    runInspect()
  }, [busy, filePath, runInspect, sniff])

  async function runGzipInspect() {
    if (!filePath || busy) return
    const requestFilePath = filePath
    const requestSniff = sniff
    const requestVersion = captureVersion()
    const seq = gzipSeqRef.current + 1
    gzipSeqRef.current = seq
    setGzipReport(null)
    const taskId = createTaskId('gz-inspect')
    onTaskStart(taskId, '正在零落盘流式直检 .gz 压缩文件…', requestFilePath)
    let outcome: TaskOutcome = { status: 'error', summary: '.gz 直检未完成' }
    try {
      const result = await inspectGzip(
        taskId,
        requestFilePath,
        {
          delimiter: delimiter ? delimiter[0] : ',',
          csvQuoted,
          maxIssues: 50,
        },
        (progress) => onTaskProgress(taskId, progress),
      )
      const summary = result.healthy
        ? `.gz 直检通过：共 ${result.lineCount.toLocaleString()} 行`
        : `.gz 直检发现 ${result.invalidUtf8Lines + result.formatMismatchLines} 处异常`
      outcome = { status: result.healthy ? 'success' : 'error', summary }
      const snapshot = snapshotRef.current
      if (
        !isVersionCurrent(requestVersion) ||
        seq !== gzipSeqRef.current ||
        snapshot.filePath !== requestFilePath ||
        snapshot.sniff !== requestSniff
      ) {
        return
      }
      setGzipReport(result)
      onNotify(result.healthy ? 'info' : 'error', summary)
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (
        isVersionCurrent(requestVersion) &&
        seq === gzipSeqRef.current &&
        snapshotRef.current.filePath === requestFilePath
      ) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runJsonlInspect() {
    if (!filePath || busy) return
    const requestFilePath = filePath
    const requestSniff = sniff
    const requestVersion = captureVersion()
    const seq = jsonlSeqRef.current + 1
    jsonlSeqRef.current = seq
    setJsonlReport(null)
    const taskId = createTaskId('jsonl-inspect')
    onTaskStart(taskId, '正在流式校验 JSONL / NDJSON 文件…', requestFilePath)
    let outcome: TaskOutcome = { status: 'error', summary: 'JSONL 校验未完成' }
    try {
      const result = await inspectJsonl(taskId, requestFilePath, 50, (progress) =>
        onTaskProgress(taskId, progress),
      )
      const summary = result.healthy
        ? `JSONL 校验通过：${result.validObjects.toLocaleString()} 条有效对象`
        : `JSONL 发现 ${result.invalidLines} 行非法 JSON`
      outcome = { status: result.healthy ? 'success' : 'error', summary }
      const snapshot = snapshotRef.current
      if (
        !isVersionCurrent(requestVersion) ||
        seq !== jsonlSeqRef.current ||
        snapshot.filePath !== requestFilePath ||
        snapshot.sniff !== requestSniff
      ) {
        return
      }
      setJsonlReport(result)
      onNotify(result.healthy ? 'info' : 'error', summary)
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (
        isVersionCurrent(requestVersion) &&
        seq === jsonlSeqRef.current &&
        snapshotRef.current.filePath === requestFilePath
      ) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runRulesValidate() {
    if (!filePath || busy) return
    const requestFilePath = filePath
    const requestSniff = sniff
    const requestVersion = captureVersion()
    const seq = rulesSeqRef.current + 1
    rulesSeqRef.current = seq
    setRulesReport(null)
    const taskId = createTaskId('rules')
    onTaskStart(taskId, '正在执行金额与笔数汇总核对…', requestFilePath)
    let outcome: TaskOutcome = { status: 'error', summary: '规则核对未完成' }
    try {
      const col = amountCol.trim() ? Number(amountCol.trim()) : null
      const count = expectedCount.trim() ? Number(expectedCount.trim()) : null
      const result = await validateRules(
        taskId,
        requestFilePath,
        {
          delimiter: delimiter ? delimiter[0] : ',',
          csvQuoted,
          hasHeader: true,
          amountColumn: col !== null && col >= 0 ? col : null,
          expectedRecordCount: count !== null && count >= 0 ? count : null,
          expectedAmountSum: expectedSum.trim() || null,
          columnRules: [],
          maxIssues: 50,
        },
        (progress) => onTaskProgress(taskId, progress),
      )
      const summary = result.passed ? '汇总与规则核对通过' : '汇总或规则核对存在差异'
      outcome = { status: 'success', summary }
      const snapshot = snapshotRef.current
      if (
        !isVersionCurrent(requestVersion) ||
        seq !== rulesSeqRef.current ||
        snapshot.filePath !== requestFilePath ||
        snapshot.sniff !== requestSniff
      ) {
        return
      }
      setRulesReport(result)
      onNotify('info', summary)
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (
        isVersionCurrent(requestVersion) &&
        seq === rulesSeqRef.current &&
        snapshotRef.current.filePath === requestFilePath
      ) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function copySha256() {
    if (!report) return
    try {
      await navigator.clipboard.writeText(report.sha256)
      setCopiedSha(true)
      if (copiedTimerRef.current !== null) window.clearTimeout(copiedTimerRef.current)
      copiedTimerRef.current = window.setTimeout(() => {
        setCopiedSha(false)
        copiedTimerRef.current = null
      }, 1500)
    } catch {
      onNotify('error', '复制到剪贴板失败')
    }
  }

  async function exportReport(kind: 'json' | 'md') {
    if (!report || !reportState) return
    const requestFilePath = filePath
    const requestSniff = sniff
    const requestVersion = captureVersion()
    const targetReportSeq = reportState.reportSeq
    const targetReport = report
    const ext = kind === 'json' ? 'json' : 'md'
    const target = await pickSavePath(`${targetReport.fileName}.inspect.${ext}`)
    if (!target) return
    const snapshot = snapshotRef.current
    if (
      !isVersionCurrent(requestVersion) ||
      activeReportSeqRef.current !== targetReportSeq ||
      snapshot.filePath !== requestFilePath ||
      snapshot.sniff !== requestSniff
    ) {
      return
    }
    try {
      const content =
        kind === 'json'
          ? JSON.stringify(targetReport, null, 2)
          : buildInspectMarkdownReport(targetReport)
      await writeTextFile(target, content)
      onNotify('info', `预检报告已导出至：${target}`)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  const taskCallbacks: InspectTaskCallbacks = {
    onTaskStart,
    onTaskProgress,
    onTaskEnd,
    onNotify,
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <UiTabs
          value={activeSubTab}
          items={INSPECT_TABS}
          ariaLabel="预检子视图"
          onChange={(next) => setActiveSubTab(next)}
        />

        {activeSubTab === 'basic' && (
          <div className="flex flex-wrap gap-2">
            {isGzipFile && (
              <UiButton
                size="sm"
                variant="primary"
                disabled={busy}
                onClick={() => void runGzipInspect()}
              >
                <FileArchive className="h-3.5 w-3.5" /> 检查 .gz 压缩包
              </UiButton>
            )}
            {isJsonlFile && (
              <UiButton
                size="sm"
                variant="primary"
                disabled={busy}
                onClick={() => void runJsonlInspect()}
              >
                <FileJson2 className="h-3.5 w-3.5" /> 检查 JSONL 格式
              </UiButton>
            )}
          </div>
        )}
      </div>

      {activeSubTab !== 'basic' ? (
        <InspectExtraTabs
          tab={activeSubTab}
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter || ','}
          busy={busy}
          droppedDir={droppedDir}
          {...taskCallbacks}
        />
      ) : (
        <InspectBasicTab
          filePath={filePath}
          busy={busy}
          delimiter={delimiter}
          csvQuoted={csvQuoted}
          fixedWidth={fixedWidth}
          skipHeader={skipHeader}
          skipFooter={skipFooter}
          report={report}
          copiedSha={copiedSha}
          gzipReport={gzipReport}
          jsonlReport={jsonlReport}
          rulesReport={rulesReport}
          amountCol={amountCol}
          expectedCount={expectedCount}
          expectedSum={expectedSum}
          onDelimiterChange={setDelimiter}
          onCsvQuotedChange={setCsvQuoted}
          onFixedWidthChange={setFixedWidth}
          onSkipHeaderChange={setSkipHeader}
          onSkipFooterChange={setSkipFooter}
          onAmountColChange={setAmountCol}
          onExpectedCountChange={setExpectedCount}
          onExpectedSumChange={setExpectedSum}
          onRunInspect={runInspect}
          onRunRulesValidate={() => void runRulesValidate()}
          onCopySha={() => void copySha256()}
          onExportReport={(kind) => void exportReport(kind)}
          onJumpToLine={onJumpToLine}
        />
      )}
    </div>
  )
}
