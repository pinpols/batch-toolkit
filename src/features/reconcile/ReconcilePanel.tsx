import { useLayoutEffect, useRef, useState } from 'react'
import { Download, FolderOpen, GitCompareArrows } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { useScopedVersion } from '@/hooks/useScopedVersion'
import { deriveSiblingPath, formatDuration } from '@/lib/format'
import { createTaskId, pickLocalFile, pickSavePath, reconcileFiles, writeTextFile } from '@/lib/ipc'
import { formatReconcileReportMarkdown } from '@/lib/reportExport'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type { ReconcileReport, TaskProgress } from '@/types/toolkit'

export interface ReconcilePanelProps {
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

function parseIndexList(raw: string): number[] {
  return raw
    .split(',')
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
    .map((s) => Number(s))
    .filter((n) => Number.isInteger(n) && n >= 0)
}

function diffKindLabel(kind: string): string {
  if (kind === 'VALUE_MISMATCH') return '内容不一致'
  if (kind === 'LEFT_ONLY') return '仅左侧存在'
  return '仅右侧存在'
}

/** 离线双文件对账面板：主键/整行核对、金额容差、重复主键提示与差异导出。 */
export function ReconcilePanel({
  filePath,
  fileVersion = 0,
  delimiter,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: ReconcilePanelProps) {
  const [rightPath, setRightPath] = useState('')
  const [rightFileVersion, setRightFileVersion] = useState(0)
  const [keyColumn, setKeyColumn] = useState('0')
  const [ignoreColumnsRaw, setIgnoreColumnsRaw] = useState('')
  const [amountColumnRaw, setAmountColumnRaw] = useState('')
  const [amountTolerance, setAmountTolerance] = useState('')
  const [skipHeader, setSkipHeader] = useState(true)
  const [reportState, setReportState] = useState<{
    scopeVersion: number
    reportSeq: number
    signature: string
    report: ReconcileReport
  } | null>(null)

  const reconcileSignature = JSON.stringify([
    fileVersion,
    filePath,
    rightFileVersion,
    rightPath.trim(),
    delimiter ? delimiter[0] : ',',
    keyColumn,
    ignoreColumnsRaw,
    amountColumnRaw,
    amountTolerance.trim(),
    skipHeader,
  ])
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(reconcileSignature)
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    // 输入路径或任意对账参数变动后立即清空旧报告，杜绝 B -> C -> B 往返时旧报告复活
    setReportState(null)
  }

  const reconcileSeqRef = useRef(0)
  const activeReportSeqRef = useRef(0)
  const reconcileSignatureRef = useRef(reconcileSignature)
  const busyRef = useRef(busy)
  useLayoutEffect(() => {
    reconcileSignatureRef.current = reconcileSignature
    activeReportSeqRef.current = reportState?.reportSeq ?? 0
    busyRef.current = busy
  }, [busy, reconcileSignature, reportState])

  // 仅当输入快照版本号与参数签名均与当前报告严格一致时才展示并允许导出
  const report =
    reportState &&
    reportState.scopeVersion === scopeVersion &&
    reportState.signature === reconcileSignature
      ? reportState.report
      : null

  async function exportReconcileMd() {
    if (!report || !reportState) return
    const requestVersion = captureVersion()
    const requestSignature = reconcileSignature
    const targetReportSeq = reportState.reportSeq
    const targetReport = report
    const out = await pickSavePath(
      `${deriveSiblingPath(targetReport.leftFile, 'reconcile_report')}.md`,
    )
    if (
      !out ||
      !isVersionCurrent(requestVersion) ||
      reconcileSignatureRef.current !== requestSignature ||
      activeReportSeqRef.current !== targetReportSeq
    ) {
      return
    }
    try {
      await writeTextFile(out, formatReconcileReportMarkdown(targetReport))
      onNotify('info', `已导出对账诊断报告：${out}`)
    } catch (e) {
      onNotify('error', String(e))
    }
  }

  async function pickRightFile() {
    const selected = await pickLocalFile()
    if (selected) {
      // 同路径重新选择文件也代表文件内容可能已更新，递增版本立即作废旧报告
      setRightPath(selected)
      setRightFileVersion((version) => version + 1)
    }
  }

  async function runReconcile(withExport = false) {
    if (!filePath || !rightPath.trim() || busy) return
    const requestLeftPath = filePath
    const requestRightPath = rightPath.trim()
    const requestVersion = captureVersion()
    const requestSignature = reconcileSignature
    const seq = reconcileSeqRef.current + 1
    reconcileSeqRef.current = seq
    let exportDiffPath: string | null = null
    if (withExport) {
      exportDiffPath = await pickSavePath('reconcile-diff.csv')
      if (
        !exportDiffPath ||
        !isVersionCurrent(requestVersion) ||
        seq !== reconcileSeqRef.current ||
        reconcileSignatureRef.current !== requestSignature ||
        busyRef.current
      ) {
        return
      }
    }
    // 每次正式发起新一轮对账即刻作废上一份报告，避免二次执行失败后残留并误导出旧报告
    activeReportSeqRef.current = 0
    setReportState(null)
    const taskId = createTaskId('reconcile')
    onTaskStart(taskId, '正在流式执行双文件离线对账…', requestLeftPath)
    let outcome: TaskOutcome = { status: 'error', summary: '对账未完成' }
    try {
      const parsedKeys = parseIndexList(keyColumn)
      const parsedIgnores = parseIndexList(ignoreColumnsRaw)
      const amtCol = amountColumnRaw.trim() ? Number(amountColumnRaw.trim()) : null
      const res = await reconcileFiles(
        taskId,
        requestLeftPath,
        requestRightPath,
        {
          delimiter: delimiter ? delimiter[0] : ',',
          csvQuoted: true,
          keyColumn: parsedKeys.length === 1 ? parsedKeys[0] : null,
          keyColumns: parsedKeys.length > 1 ? parsedKeys : [],
          ignoreColumns: parsedIgnores,
          amountColumn: amtCol !== null && Number.isInteger(amtCol) && amtCol >= 0 ? amtCol : null,
          amountTolerance: amountTolerance.trim() || null,
          skipHeader,
          maxDiffs: 100,
          maxKeys: null,
          exportDiffPath,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const summary = res.identical
        ? `对账完全一致（${res.matchedCount.toLocaleString()} 条，耗时 ${formatDuration(res.elapsedMs)}）`
        : `发现差异：左多 ${res.leftOnlyCount} / 右多 ${res.rightOnlyCount} / 内容不符 ${res.mismatchCount}`
      outcome = {
        status: res.identical ? 'success' : 'error',
        summary,
        outputPath: res.exportedPath,
      }
      // 若期间输入路径、版本号或参数曾变动，丢弃迟到结果，防止覆盖或展示陈旧对账报告
      if (
        !isVersionCurrent(requestVersion) ||
        seq !== reconcileSeqRef.current ||
        reconcileSignatureRef.current !== requestSignature
      ) {
        return
      }
      setReportState({
        scopeVersion: requestVersion,
        reportSeq: seq,
        signature: requestSignature,
        report: res,
      })
      onNotify(res.identical ? 'info' : 'error', summary)
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (
        isVersionCurrent(requestVersion) &&
        seq === reconcileSeqRef.current &&
        reconcileSignatureRef.current === requestSignature
      ) {
        onNotify('error', String(e))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              双文件离线对账
            </h2>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              按主键或整行逐条核对左右文件，识别多出、缺失与内容差异
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2.5">
            <label className="inline-flex h-7 cursor-pointer items-center gap-1.5 text-xs text-[var(--muted-foreground)]">
              <input
                checked={skipHeader}
                onChange={(event) => setSkipHeader(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>跳过首行表头</span>
            </label>
            <UiButton
              size="sm"
              className="shrink-0 whitespace-nowrap"
              disabled={busy || !filePath || !rightPath.trim()}
              title={!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined}
              onClick={() => void runReconcile(true)}
            >
              <Download className="h-3.5 w-3.5" /> 导出差异
            </UiButton>
            <UiButton
              variant="primary"
              size="sm"
              className="shrink-0 whitespace-nowrap"
              disabled={busy || !filePath || !rightPath.trim()}
              title={!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined}
              onClick={() => void runReconcile(false)}
            >
              <GitCompareArrows className="h-3.5 w-3.5" /> 开始对比
            </UiButton>
          </div>
        </div>

        <div className="flex flex-col gap-3">
          {/* 对称双列文件槽：与下方 4 列参数栅格严格 2+2 对齐 */}
          <div className="grid grid-cols-1 gap-3 @xl:grid-cols-2">
            <div className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
              <span>左侧基准文件（当前打开）</span>
              <div
                className={`flex h-8 items-center truncate rounded-lg border border-[var(--border)] bg-[var(--muted)]/40 px-2.5 font-mono text-xs ${
                  filePath ? 'text-[var(--foreground)]' : 'text-[var(--muted-foreground)]/80'
                }`}
                title={filePath || '请先在顶栏打开或拖入左侧基准文件'}
              >
                <span className="truncate">{filePath || '尚未打开文件（拖入或 ⌘O 选择）'}</span>
              </div>
            </div>

            <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
              <span>右侧对比文件</span>
              <div className="flex items-center gap-2">
                <input
                  value={rightPath}
                  onChange={(event) => setRightPath(event.target.value)}
                  className="ot-input h-8 min-w-0 flex-1"
                  placeholder="选择或粘贴右侧文件路径"
                />
                <UiButton size="md" className="shrink-0" onClick={() => void pickRightFile()}>
                  <FolderOpen className="h-3.5 w-3.5" /> 选择
                </UiButton>
              </div>
            </label>
          </div>

          <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
            <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
              <span>匹配主键列（多列用逗号）</span>
              <input
                value={keyColumn}
                onChange={(event) => setKeyColumn(event.target.value)}
                className="ot-input w-full"
                placeholder="留空按整行对比"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
              <span>跳过不对比的列</span>
              <input
                value={ignoreColumnsRaw}
                onChange={(event) => setIgnoreColumnsRaw(event.target.value)}
                className="ot-input w-full"
                placeholder="选填，如 5,6"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
              <span>允许误差的金额列</span>
              <input
                value={amountColumnRaw}
                onChange={(event) => setAmountColumnRaw(event.target.value)}
                className="ot-input w-full"
                placeholder="选填，如 3"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
              <span>最大允许误差</span>
              <input
                value={amountTolerance}
                onChange={(event) => setAmountTolerance(event.target.value)}
                className="ot-input w-full"
                placeholder="选填，如 0.01"
              />
            </label>
          </div>
        </div>
      </section>

      {report && (
        <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-xs font-medium text-[var(--foreground)]">对账结果汇总</span>
              {((report.duplicateLeftKeys ?? 0) > 0 || (report.duplicateRightKeys ?? 0) > 0) && (
                <UiBadge tone="warning">
                  重复主键：左 {(report.duplicateLeftKeys ?? 0).toLocaleString()} / 右{' '}
                  {(report.duplicateRightKeys ?? 0).toLocaleString()}
                </UiBadge>
              )}
            </div>
            <UiButton variant="secondary" size="sm" onClick={() => void exportReconcileMd()}>
              <Download className="h-3.5 w-3.5" /> 导出报告 (.md)
            </UiButton>
          </div>
          <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
            <div className="ot-tile">
              <div className="text-[11px] text-[var(--muted-foreground)]">完全一致</div>
              <div className="mt-1 font-mono text-base font-semibold tabular text-[var(--success)]">
                {report.matchedCount.toLocaleString()}
              </div>
            </div>
            <div className="ot-tile">
              <div className="text-[11px] text-[var(--muted-foreground)]">仅左侧存在</div>
              <div className="mt-1 font-mono text-base font-semibold tabular text-[var(--warning)]">
                {report.leftOnlyCount.toLocaleString()}
              </div>
            </div>
            <div className="ot-tile">
              <div className="text-[11px] text-[var(--muted-foreground)]">仅右侧存在</div>
              <div className="mt-1 font-mono text-base font-semibold tabular text-[var(--warning)]">
                {report.rightOnlyCount.toLocaleString()}
              </div>
            </div>
            <div className="ot-tile">
              <div className="text-[11px] text-[var(--muted-foreground)]">内容不一致</div>
              <div className="mt-1 font-mono text-base font-semibold tabular text-[var(--destructive)]">
                {report.mismatchCount.toLocaleString()}
              </div>
            </div>
          </div>

          {report.diffs.length > 0 && (
            <div className="mt-3 overflow-x-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-[var(--border)] text-[var(--muted-foreground)]">
                    <th className="py-2 pr-3 font-medium">差异类型</th>
                    <th className="py-2 pr-3 font-medium">主键</th>
                    <th className="py-2 pr-3 font-medium">左行 / 右行</th>
                    <th className="py-2 font-medium">说明</th>
                  </tr>
                </thead>
                <tbody>
                  {report.diffs.map((item, idx) => (
                    <tr key={`${item.key}-${idx}`} className="border-b border-[var(--border)]/60">
                      <td className="py-1.5 pr-3">
                        <UiBadge
                          tone={item.kind === 'VALUE_MISMATCH' ? 'destructive' : 'warning'}
                          title={item.kind}
                        >
                          {diffKindLabel(item.kind)}
                        </UiBadge>
                      </td>
                      <td className="py-1.5 pr-3 font-mono">{item.key}</td>
                      <td className="py-1.5 pr-3 font-mono tabular">
                        {item.leftLine ?? '-'} / {item.rightLine ?? '-'}
                      </td>
                      <td className="py-1.5">{item.detail}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>
      )}
    </div>
  )
}
