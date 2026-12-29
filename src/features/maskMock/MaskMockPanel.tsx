import { useLayoutEffect, useRef, useState } from 'react'
import { Download, Plus, Shield, Sparkles, Trash2 } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, generateMockFile, maskFile, pickSavePath, writeTextFile } from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type {
  ColumnMaskRule,
  MaskReport,
  MockFormat,
  MockGenerateReport,
  TaskProgress,
} from '@/types/toolkit'

export interface MaskMockPanelProps {
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** 脱敏造数面板：多列敏感字段离线脱敏、合规审计导出与仿真样本生成。 */
export function MaskMockPanel({
  filePath,
  fileVersion = 0,
  delimiter,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: MaskMockPanelProps) {
  // 离线脱敏多列规则
  const [maskRules, setMaskRules] = useState<ColumnMaskRule[]>([
    { columnIndex: 2, strategy: 'NAME' },
    { columnIndex: 3, strategy: 'PHONE' },
    { columnIndex: 4, strategy: 'BANK_CARD' },
  ])
  const [maskGenChk, setMaskGenChk] = useState(true)
  const [maskHasHeader, setMaskHasHeader] = useState(true)
  const [maskAuditSnapshot, setMaskAuditSnapshot] = useState<{
    scopeVersion: number
    reportSeq: number
    sourcePath: string
    rules: ColumnMaskRule[]
    report: MaskReport
  } | null>(null)
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setMaskAuditSnapshot(null)
  }
  const maskSeqRef = useRef(0)
  const activeSnapshotSeqRef = useRef(0)
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)
  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
    activeSnapshotSeqRef.current = maskAuditSnapshot?.reportSeq ?? 0
  }, [busy, filePath, maskAuditSnapshot])

  // 仅当文件作用域版本号与路径均与脱敏报告来源一致时展示报告与审计导出入口
  const maskReport =
    maskAuditSnapshot &&
    maskAuditSnapshot.scopeVersion === scopeVersion &&
    maskAuditSnapshot.sourcePath === filePath
      ? maskAuditSnapshot.report
      : null

  // 仿真造数参数
  const [mockFormat, setMockFormat] = useState<MockFormat>('CSV')
  const [mockRows, setMockRows] = useState(10000)
  const [mockBadEvery, setMockBadEvery] = useState(0)
  const [mockGenChk, setMockGenChk] = useState(true)
  const [mockReport, setMockReport] = useState<MockGenerateReport | null>(null)

  function addMaskRule() {
    setMaskRules((prev) => {
      const nextCol = prev.length > 0 ? prev[prev.length - 1].columnIndex + 1 : 0
      return [...prev, { columnIndex: nextCol, strategy: 'REDACT' }]
    })
  }

  function removeMaskRule(index: number) {
    setMaskRules((prev) => (prev.length > 1 ? prev.filter((_, i) => i !== index) : prev))
  }

  function updateMaskRule(index: number, patch: Partial<ColumnMaskRule>) {
    setMaskRules((prev) => prev.map((rule, i) => (i === index ? { ...rule, ...patch } : rule)))
  }

  async function exportMaskAuditReport() {
    if (
      !maskAuditSnapshot ||
      maskAuditSnapshot.scopeVersion !== scopeVersion ||
      maskAuditSnapshot.sourcePath !== filePath
    ) {
      return
    }
    const requestVersion = captureVersion()
    const snapshot = maskAuditSnapshot
    const target = await pickSavePath('mask-audit-report.md')
    if (
      !target ||
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== snapshot.sourcePath ||
      activeSnapshotSeqRef.current !== snapshot.reportSeq
    ) {
      return
    }
    // 审计报告严格使用实际执行脱敏时锁定的源文件与规则快照，防止后续改规则污染合规审计摘要
    const rulesText = snapshot.rules
      .map((r) => `- 列 \`${r.columnIndex}\` → \`${r.strategy}\``)
      .join('\n')
    const md = [
      '# OttoK 离线脱敏合规审计摘要',
      '',
      `- 脱敏时间：${new Date().toISOString()}`,
      `- 源文件：\`${snapshot.sourcePath}\``,
      `- 脱敏产物：\`${snapshot.report.outputPath}\``,
      `- 伴随 .chk：\`${snapshot.report.chkPath ?? '未生成'}\``,
      `- 总处理行数：${snapshot.report.totalLines.toLocaleString()}`,
      `- 已脱敏单元格：${snapshot.report.maskedCells.toLocaleString()}`,
      '',
      '## 应用的脱敏规则',
      rulesText,
    ].join('\n')
    try {
      await writeTextFile(target, md)
      onNotify('info', `脱敏合规审计报告已导出至：${target}`)
    } catch (e) {
      onNotify('error', String(e))
    }
  }

  async function runMask() {
    if (!filePath || busy || maskRules.length === 0) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const seq = maskSeqRef.current + 1
    maskSeqRef.current = seq
    const appliedRules: ColumnMaskRule[] = maskRules.map((r) => ({
      columnIndex: Math.max(0, Number(r.columnIndex) || 0),
      strategy: r.strategy,
    }))
    const out = await pickSavePath(deriveSiblingPath(requestPath, 'masked'))
    if (
      !out ||
      !isVersionCurrent(requestVersion) ||
      seq !== maskSeqRef.current ||
      filePathRef.current !== requestPath ||
      busyRef.current
    ) {
      return
    }
    // 正式开始新一轮脱敏即刻清空上一次脱敏报告与审计快照，避免二次失败残留旧审计报告
    activeSnapshotSeqRef.current = 0
    setMaskAuditSnapshot(null)
    const taskId = createTaskId('mask')
    onTaskStart(taskId, '正在流式执行多列敏感字段离线脱敏…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '离线脱敏未完成' }
    try {
      const res = await maskFile(
        taskId,
        requestPath,
        {
          outputPath: out,
          delimiter: delimiter ? delimiter[0] : ',',
          csvQuoted: true,
          hasHeader: maskHasHeader,
          rules: appliedRules,
          generateChk: maskGenChk,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const zeroHit = res.maskedCells === 0 && res.totalLines > 0
      const summary = zeroHit
        ? `脱敏完成但命中 0 个单元格（共 ${res.totalLines} 行），请检查列号（0-based）或是否误勾了「首行为表头」`
        : `脱敏完成：已脱敏 ${res.maskedCells.toLocaleString()} 个单元格 → ${res.outputPath}`
      outcome = {
        status: zeroHit ? 'error' : 'success',
        summary,
        outputPath: res.outputPath,
      }
      if (
        isVersionCurrent(requestVersion) &&
        seq === maskSeqRef.current &&
        filePathRef.current === requestPath
      ) {
        setMaskAuditSnapshot({
          scopeVersion: requestVersion,
          reportSeq: seq,
          sourcePath: requestPath,
          rules: appliedRules,
          report: res,
        })
        onNotify(zeroHit ? 'error' : 'info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (
        isVersionCurrent(requestVersion) &&
        seq === maskSeqRef.current &&
        filePathRef.current === requestPath
      ) {
        onNotify('error', String(e))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runMock() {
    if (busy) return
    const defaultName = mockFormat === 'CSV' ? 'mock_orders.csv' : 'mock_orders.dat'
    const out = await pickSavePath(defaultName)
    if (!out || busyRef.current) return
    setMockReport(null)
    const taskId = createTaskId('mock')
    // 仿真造数为纯合成输出，无输入源文件，显式传 null 避免误绑定当前工作台打开的文件
    onTaskStart(taskId, `正在流式生成 ${mockRows.toLocaleString()} 行仿真测试文件…`, null)
    let outcome: TaskOutcome = { status: 'error', summary: '仿真造数未完成' }
    try {
      const res = await generateMockFile(
        taskId,
        {
          outputPath: out,
          format: mockFormat,
          rowCount: Math.max(1, Number(mockRows) || 1000),
          delimiter: delimiter ? delimiter[0] : ',',
          badRowEvery: Math.max(0, Number(mockBadEvery) || 0),
          generateChk: mockGenChk,
        },
        (p) => onTaskProgress(taskId, p),
      )
      setMockReport(res)
      const summary = `仿真文件已生成：${formatBytes(res.byteSize)}（共 ${res.totalLines.toLocaleString()} 行）`
      outcome = { status: 'success', summary, outputPath: res.outputPath }
      onNotify('info', summary)
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      onNotify('error', String(e))
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  return (
    <div className="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
      <section className="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div>
          <div className="mb-3.5 flex items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
            <div className="min-w-0">
              <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                敏感信息脱敏
              </h2>
              <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
                本地一键隐藏姓名、手机号、银行卡等隐私内容，数据不上传
              </p>
            </div>
            <UiButton
              variant="primary"
              size="sm"
              className="w-28 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath}
              title={!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined}
              onClick={() => void runMask()}
            >
              <Shield className="h-3.5 w-3.5" /> 开始脱敏
            </UiButton>
          </div>

          <div className="flex flex-col gap-2">
            {maskRules.map((rule, idx) => (
              <div
                key={idx}
                className="grid grid-cols-[1.5rem_4.5rem_1fr_1.75rem] items-center gap-2 text-xs"
              >
                <span className="text-[var(--muted-foreground)]">列</span>
                <input
                  value={rule.columnIndex}
                  onChange={(event) =>
                    updateMaskRule(idx, { columnIndex: Number(event.target.value) })
                  }
                  type="number"
                  min="0"
                  className="ot-input w-full tabular"
                />
                <select
                  value={rule.strategy}
                  onChange={(event) =>
                    updateMaskRule(idx, {
                      strategy: event.target.value as ColumnMaskRule['strategy'],
                    })
                  }
                  className="ot-select w-full"
                >
                  <option value="NAME">姓名 (张*)</option>
                  <option value="PHONE">手机号 (138****5678)</option>
                  <option value="BANK_CARD">银行卡 (6222 **** **** 7890)</option>
                  <option value="ID_CARD">身份证 (1101**********1234)</option>
                  <option value="EMAIL">邮箱 (a***@domain.com)</option>
                  <option value="HASH_SHA256">SHA-256 哈希</option>
                  <option value="REDACT">全遮蔽 (***)</option>
                </select>
                <button
                  type="button"
                  className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--destructive)] disabled:opacity-30"
                  disabled={maskRules.length <= 1}
                  title="删除规则"
                  onClick={() => removeMaskRule(idx)}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        </div>

        <div>
          <div className="mt-3.5 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)]/50 pt-3 text-xs">
            <UiButton size="sm" variant="ghost" onClick={addMaskRule}>
              <Plus className="h-3.5 w-3.5" /> 添加脱敏列
            </UiButton>
            <div className="flex flex-wrap items-center gap-3">
              <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
                <input
                  checked={maskHasHeader}
                  onChange={(event) => setMaskHasHeader(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>首行为表头（跳过首行）</span>
              </label>
              <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
                <input
                  checked={maskGenChk}
                  onChange={(event) => setMaskGenChk(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>同时生成 .chk</span>
              </label>
            </div>
          </div>

          {maskReport && (
            <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="flex min-w-0 items-center gap-2">
                <UiBadge tone="success">脱敏 {maskReport.maskedCells.toLocaleString()} 处</UiBadge>
                <span className="truncate font-mono text-[11px] text-[var(--muted-foreground)]">
                  {maskReport.outputPath}
                </span>
              </div>
              <UiButton size="sm" variant="ghost" onClick={() => void exportMaskAuditReport()}>
                <Download className="h-3.5 w-3.5" /> 导出审计报告
              </UiButton>
            </div>
          )}
        </div>
      </section>

      <section className="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div>
          <div className="mb-3.5 flex items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
            <div className="min-w-0">
              <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                生成测试样本文件
              </h2>
              <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
                快速生成指定行数的模拟数据，可选按比例插入异常行和 .chk
              </p>
            </div>
            <UiButton
              variant="primary"
              size="sm"
              className="w-28 shrink-0 whitespace-nowrap"
              disabled={busy}
              onClick={() => void runMock()}
            >
              <Sparkles className="h-3.5 w-3.5" /> 生成样本
            </UiButton>
          </div>

          <div className="grid grid-cols-2 gap-3 text-xs">
            <label className="flex flex-col gap-1 text-[var(--muted-foreground)]">
              <span>输出格式</span>
              <select
                value={mockFormat}
                onChange={(event) => setMockFormat(event.target.value as MockFormat)}
                className="ot-select w-full"
              >
                <option value="CSV">CSV</option>
                <option value="FIXED_WIDTH">定长 (48B)</option>
              </select>
            </label>
            <label className="flex flex-col gap-1 text-[var(--muted-foreground)]">
              <span>生成行数</span>
              <input
                value={mockRows}
                onChange={(event) => setMockRows(Number(event.target.value))}
                type="number"
                min="1"
                className="ot-input w-full tabular"
              />
            </label>
            <label className="col-span-2 flex flex-col gap-1 text-[var(--muted-foreground)]">
              <span>每隔多少行插入 1 条异常行（0 为不插入）</span>
              <input
                value={mockBadEvery}
                onChange={(event) => setMockBadEvery(Number(event.target.value))}
                type="number"
                min="0"
                className="ot-input w-full tabular"
              />
            </label>
          </div>
        </div>

        <div>
          <div className="mt-3.5 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)]/50 pt-3 text-xs">
            <div className="flex items-center gap-1">
              <UiButton size="sm" variant="ghost" onClick={() => setMockRows(10000)}>
                1 万行
              </UiButton>
              <UiButton size="sm" variant="ghost" onClick={() => setMockRows(100000)}>
                10 万行
              </UiButton>
            </div>
            <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input
                checked={mockGenChk}
                onChange={(event) => setMockGenChk(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>附带生成 .chk</span>
            </label>
          </div>

          {mockReport && (
            <div className="mt-2.5 flex flex-wrap gap-2 text-xs">
              <UiBadge tone="success">{formatBytes(mockReport.byteSize)}</UiBadge>
              {mockReport.injectedBadLines > 0 && (
                <UiBadge tone="warning">注入坏行 {mockReport.injectedBadLines}</UiBadge>
              )}
            </div>
          )}
        </div>
      </section>
    </div>
  )
}
