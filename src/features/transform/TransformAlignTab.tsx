import { useLayoutEffect, useRef, useState } from 'react'
import { Columns3, Plus, Split, Trash2, Wrench } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import {
  appendFixedField,
  createDefaultFixedFields,
  patchFixedFieldAt,
  removeFixedFieldAt,
  sanitizeFixedFields,
} from '@/features/transform/fixedFieldHelpers'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { deriveSiblingPath } from '@/lib/format'
import { createTaskId, pickLocalDirectory, pickSavePath, revealInFolder } from '@/lib/ipc'
import {
  alignDelimitedFile,
  checkOrAlignFixedWidth,
  convertFixedDelimited,
  splitByColumn,
} from '@/lib/ipcOps'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type {
  ByteWidthEncoding,
  ColumnSplitReport,
  DelimitedAlignReport,
  FixedConvertDirection,
  FixedConvertReport,
  FixedFieldSpec,
  FixedWidthReport,
  OverflowPolicy,
} from '@/types/ops'
import type { TaskProgress } from '@/types/toolkit'

export interface TransformAlignTabProps {
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** 列对齐与定长页签：分隔符列数对齐、按列值分组拆分、定长字节宽检测与互转。 */
export function TransformAlignTab({
  filePath,
  fileVersion = 0,
  delimiter,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: TransformAlignTabProps) {
  // 1. 分隔符列数对齐
  const [expectedColumns, setExpectedColumns] = useState(6)
  const [padValue, setPadValue] = useState('')
  const [overflowPolicy, setOverflowPolicy] = useState<OverflowPolicy>('MERGE_LAST')
  const [keepHeader, setKeepHeader] = useState(true)
  const [alignReport, setAlignReport] = useState<DelimitedAlignReport | null>(null)

  // 2. 定长字段检测 / 对齐 / 互转
  const [fixedEncoding, setFixedEncoding] = useState<ByteWidthEncoding>('GBK')
  const [fixedTruncate, setFixedTruncate] = useState(true)
  const [fixedFields, setFixedFields] = useState<FixedFieldSpec[]>(createDefaultFixedFields)
  const [fixedReport, setFixedReport] = useState<FixedWidthReport | null>(null)
  const [fixedConvertDir, setFixedConvertDir] =
    useState<FixedConvertDirection>('FIXED_TO_DELIMITED')
  const [fixedConvertHeader, setFixedConvertHeader] = useState(true)
  const [, setFixedConvertReport] = useState<FixedConvertReport | null>(null)

  // 3. 按列值分组拆分
  const [splitColIndex, setSplitColIndex] = useState(1)
  const [splitColHasHeader, setSplitColHasHeader] = useState(true)
  const [splitColPrefix, setSplitColPrefix] = useState('group_')
  const [splitColReport, setSplitColReport] = useState<ColumnSplitReport | null>(null)

  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setAlignReport(null)
    setFixedReport(null)
    setFixedConvertReport(null)
    setSplitColReport(null)
  }
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)
  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
  }, [busy, filePath])
  const isScopeActive = (path: string, version: number) =>
    isVersionCurrent(version) && filePathRef.current === path

  const addFixedField = () => setFixedFields(appendFixedField)
  const removeFixedField = (idx: number) => setFixedFields((prev) => removeFixedFieldAt(prev, idx))
  const updateFixedField = (idx: number, patch: Partial<FixedFieldSpec>) =>
    setFixedFields((prev) => patchFixedFieldAt(prev, idx, patch))

  async function runDelimitedAlign() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const out = await pickSavePath(deriveSiblingPath(requestPath, 'aligned'))
    if (!out || !isScopeActive(requestPath, requestVersion) || busyRef.current) return
    setAlignReport(null)
    const taskId = createTaskId('align')
    onTaskStart(taskId, '正在流式对齐分隔符列数…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '列数对齐未完成' }
    try {
      const res = await alignDelimitedFile(
        taskId,
        requestPath,
        out,
        {
          delimiter: delimiter || ',',
          expectedColumns: Math.max(1, expectedColumns),
          csvQuoted: true,
          keepHeader,
          padValue,
          overflowPolicy,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const summary = `列数对齐完成：补列 ${res.paddedLines} 行，多列修复 ${res.overflowFixedLines} 行`
      outcome = { status: 'success', summary, outputPath: out }
      if (isScopeActive(requestPath, requestVersion)) {
        setAlignReport(res)
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (isScopeActive(requestPath, requestVersion)) onNotify('error', String(e))
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runFixedWidth(withOutput: boolean) {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    let out: string | null = null
    if (withOutput) {
      out = await pickSavePath(deriveSiblingPath(requestPath, 'fixed_aligned'))
      if (!out || !isScopeActive(requestPath, requestVersion) || busyRef.current) return
    }
    setFixedReport(null)
    const taskId = createTaskId('fixed')
    onTaskStart(
      taskId,
      withOutput ? '正在流式对齐定长文件…' : '正在流式检测定长字节宽…',
      requestPath,
    )
    let outcome: TaskOutcome = { status: 'error', summary: '定长处理未完成' }
    try {
      const res = await checkOrAlignFixedWidth(
        taskId,
        requestPath,
        out,
        {
          fields: sanitizeFixedFields(fixedFields),
          encoding: fixedEncoding,
          truncateOverflow: fixedTruncate,
          maxIssues: 30,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const summary = `定长检测完成（期望 ${res.expectedLineBytes}B）：合格 ${res.validLines} 行，偏短 ${res.shortLines}，偏长 ${res.longLines}`
      outcome = { status: 'success', summary, outputPath: out }
      if (isScopeActive(requestPath, requestVersion)) {
        setFixedReport(res)
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (isScopeActive(requestPath, requestVersion)) onNotify('error', String(e))
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runFixedConvert() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const suffix = fixedConvertDir === 'FIXED_TO_DELIMITED' ? 'from_fixed' : 'to_fixed'
    const out = await pickSavePath(deriveSiblingPath(requestPath, suffix))
    if (!out || !isScopeActive(requestPath, requestVersion) || busyRef.current) return
    setFixedConvertReport(null)
    const taskId = createTaskId('fixed_convert')
    onTaskStart(taskId, '正在流式执行定长与分隔符互转…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '定长互转未完成' }
    try {
      const res = await convertFixedDelimited(
        taskId,
        requestPath,
        out,
        {
          direction: fixedConvertDir,
          fields: sanitizeFixedFields(fixedFields),
          delimiter: delimiter || ',',
          encoding: fixedEncoding,
          csvQuoted: true,
          hasHeader: fixedConvertHeader,
          trimPadding: true,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const summary = `互转完成：处理 ${res.processedLines} 行，超长安全截断 ${res.truncatedFields} 字段`
      outcome = { status: 'success', summary, outputPath: out }
      if (isScopeActive(requestPath, requestVersion)) {
        setFixedConvertReport(res)
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (isScopeActive(requestPath, requestVersion)) onNotify('error', String(e))
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runSplitByColumn() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const dir = await pickLocalDirectory()
    if (!dir || !isScopeActive(requestPath, requestVersion) || busyRef.current) return
    setSplitColReport(null)
    const taskId = createTaskId('split_col')
    onTaskStart(taskId, '正在按列值流式分组拆分…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '分组拆分未完成' }
    try {
      const res = await splitByColumn(
        taskId,
        requestPath,
        dir,
        {
          delimiter: delimiter || ',',
          columnIndex: Math.max(1, splitColIndex),
          csvQuoted: true,
          hasHeader: splitColHasHeader,
          filePrefix: splitColPrefix || 'part_',
          maxOpenFiles: 64,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const summary = `分组拆分完成：共生成 ${res.groupCount} 个分组文件（${res.totalDataLines} 行数据）`
      outcome = { status: 'success', summary, outputPath: dir }
      if (isScopeActive(requestPath, requestVersion)) {
        setSplitColReport(res)
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (isScopeActive(requestPath, requestVersion)) onNotify('error', String(e))
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  return (
    <div className="grid grid-cols-1 gap-3 @3xl:grid-cols-2">
      {/* 1. 分隔符列数对齐修复 */}
      <section className="ot-card flex flex-col justify-between gap-2.5 p-3">
        <div>
          <div className="mb-2.5 flex items-center justify-between gap-2 border-b border-[var(--border)]/60 pb-2">
            <div className="min-w-0">
              <h2 className="flex items-center gap-1.5 text-[13px] font-semibold tracking-tight">
                <Columns3 className="h-3.5 w-3.5 text-[var(--primary)]" />
                分隔符列数对齐修复
              </h2>
              <p className="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                缺列自动补齐填充值/空分隔符，多列支持合并末列或截断
              </p>
            </div>
            <UiButton
              variant="primary"
              size="sm"
              className="shrink-0 whitespace-nowrap"
              disabled={!filePath || busy}
              onClick={() => void runDelimitedAlign()}
            >
              <Wrench className="h-3.5 w-3.5" />
              对齐输出
            </UiButton>
          </div>
          <div className="grid grid-cols-2 gap-2 text-xs">
            <label className="flex flex-col gap-1">
              <span className="text-[var(--muted-foreground)]">期望列数</span>
              <input
                value={expectedColumns}
                onChange={(event) => setExpectedColumns(Number(event.target.value))}
                type="number"
                min="1"
                className="ot-input h-7 font-mono tabular"
              />
            </label>
            <label className="flex flex-col gap-1">
              <span className="text-[var(--muted-foreground)]">缺列填充值（默认空）</span>
              <input
                value={padValue}
                onChange={(event) => setPadValue(event.target.value)}
                type="text"
                placeholder="留空仅补分隔符"
                className="ot-input h-7"
              />
            </label>
            <label className="flex flex-col gap-1">
              <span className="text-[var(--muted-foreground)]">多列修复策略</span>
              <select
                value={overflowPolicy}
                onChange={(event) => setOverflowPolicy(event.target.value as OverflowPolicy)}
                className="ot-select h-7"
              >
                <option value="MERGE_LAST">合并多余列至末列</option>
                <option value="TRUNCATE">截断超出列</option>
              </select>
            </label>
            <label className="inline-flex h-7 cursor-pointer items-center gap-1.5 self-end">
              <input
                checked={keepHeader}
                onChange={(event) => setKeepHeader(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>保留首行表头</span>
            </label>
          </div>
        </div>
        {alignReport && (
          <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] text-[var(--muted-foreground)] tabular">
            <span>
              补列 {alignReport.paddedLines} · 多列修复 {alignReport.overflowFixedLines} ·{' '}
              {alignReport.elapsedMs}ms
            </span>
            <button
              type="button"
              className="cursor-pointer text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
              onClick={() => void revealInFolder(alignReport.outputPath)}
            >
              定位文件
            </button>
          </div>
        )}
      </section>

      {/* 2. 按列值分组拆分 */}
      <section className="ot-card flex flex-col justify-between gap-2.5 p-3">
        <div>
          <div className="mb-2.5 flex items-center justify-between gap-2 border-b border-[var(--border)]/60 pb-2">
            <div className="min-w-0">
              <h2 className="flex items-center gap-1.5 text-[13px] font-semibold tracking-tight">
                <Split className="h-3.5 w-3.5 text-[var(--primary)]" />
                按列值分组拆分
              </h2>
              <p className="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                按租户/机构/渠道列流式拆分成多份文件，自动保留表头
              </p>
            </div>
            <UiButton
              variant="primary"
              size="sm"
              className="shrink-0 whitespace-nowrap"
              disabled={!filePath || busy}
              onClick={() => void runSplitByColumn()}
            >
              <Split className="h-3.5 w-3.5" />
              分组拆分
            </UiButton>
          </div>
          <div className="grid grid-cols-2 gap-2 text-xs">
            <label className="flex flex-col gap-1">
              <span className="text-[var(--muted-foreground)]">分组列号（从 1 开始）</span>
              <input
                value={splitColIndex}
                onChange={(event) => setSplitColIndex(Number(event.target.value))}
                type="number"
                min="1"
                className="ot-input h-7 font-mono tabular"
              />
            </label>
            <label className="flex flex-col gap-1">
              <span className="text-[var(--muted-foreground)]">输出文件名前缀</span>
              <input
                value={splitColPrefix}
                onChange={(event) => setSplitColPrefix(event.target.value)}
                type="text"
                className="ot-input h-7 font-mono"
              />
            </label>
            <label className="col-span-2 inline-flex h-7 cursor-pointer items-center gap-1.5">
              <input
                checked={splitColHasHeader}
                onChange={(event) => setSplitColHasHeader(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>首行为表头（自动写入每个分组文件首行）</span>
            </label>
          </div>
        </div>
        {splitColReport && (
          <div className="flex items-center justify-between font-mono text-[11px] tabular">
            <UiBadge tone="success">已拆出 {splitColReport.groupCount} 组</UiBadge>
            <button
              type="button"
              className="cursor-pointer text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
              onClick={() => void revealInFolder(splitColReport.outputDir)}
            >
              打开输出目录
            </button>
          </div>
        )}
      </section>

      {/* 3. 定长文件字节宽检测 / 对齐 & 定长↔分隔符互转 */}
      <section className="ot-card col-span-1 flex flex-col gap-2.5 p-3 @3xl:col-span-2">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)]/60 pb-2">
          <div className="min-w-0">
            <h2 className="flex items-center gap-1.5 text-[13px] font-semibold tracking-tight">
              <Wrench className="h-3.5 w-3.5 text-[var(--primary)]" />
              定长文件字节宽检测 / 对齐 &amp; 定长↔分隔符互转
            </h2>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              支持 UTF-8 与 GBK/GB18030 精确字节宽（不切碎中文），左/右补齐与互转
            </p>
          </div>
          <div className="flex items-center gap-2 text-xs">
            <select
              value={fixedEncoding}
              onChange={(event) => setFixedEncoding(event.target.value as ByteWidthEncoding)}
              className="ot-select h-7"
            >
              <option value="GBK">GBK / GB18030（中文 2B）</option>
              <option value="UTF8">UTF-8（中文 3B）</option>
            </select>
            <UiButton variant="secondary" size="sm" onClick={addFixedField}>
              <Plus className="h-3.5 w-3.5" />
              新增字段
            </UiButton>
          </div>
        </div>

        <div className="overflow-x-auto rounded-lg border border-[var(--border)]">
          <table className="w-full border-collapse text-left text-[12px]">
            <thead className="bg-[var(--muted)]/50 text-[11px] text-[var(--muted-foreground)]">
              <tr>
                <th className="px-2.5 py-1.5 font-medium">字段名</th>
                <th className="px-2.5 py-1.5 font-medium">字节宽</th>
                <th className="px-2.5 py-1.5 font-medium">对齐方向</th>
                <th className="px-2.5 py-1.5 font-medium">填充字符</th>
                <th className="w-10 px-2 py-1.5"></th>
              </tr>
            </thead>
            <tbody>
              {fixedFields.map((f, idx) => (
                <tr key={idx} className="border-t border-[var(--border)]/60">
                  <td className="px-2 py-1">
                    <input
                      value={f.name}
                      onChange={(event) => updateFixedField(idx, { name: event.target.value })}
                      type="text"
                      className="ot-input h-7 w-full font-mono text-[12px]"
                    />
                  </td>
                  <td className="w-28 px-2 py-1">
                    <input
                      value={f.width}
                      onChange={(event) =>
                        updateFixedField(idx, { width: Number(event.target.value) })
                      }
                      type="number"
                      min="1"
                      className="ot-input h-7 w-full font-mono text-[12px] tabular"
                    />
                  </td>
                  <td className="w-40 px-2 py-1.5">
                    <select
                      value={f.align}
                      onChange={(event) =>
                        updateFixedField(idx, {
                          align: event.target.value as FixedFieldSpec['align'],
                        })
                      }
                      className="ot-select h-7 w-full text-[12px]"
                    >
                      <option value="LEFT">左对齐 · 右补</option>
                      <option value="RIGHT">右对齐 · 左补</option>
                    </select>
                  </td>
                  <td className="w-24 px-2 py-1.5">
                    <input
                      value={f.padChar}
                      onChange={(event) => updateFixedField(idx, { padChar: event.target.value })}
                      type="text"
                      maxLength={1}
                      className="ot-input h-7 w-full font-mono text-[12px]"
                    />
                  </td>
                  <td className="px-2 py-1.5 text-right">
                    <button
                      type="button"
                      className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--destructive)]"
                      title="删除字段"
                      onClick={() => removeFixedField(idx)}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 pt-1 text-[12px]">
          <div className="flex flex-wrap items-center gap-2">
            <UiButton
              variant="secondary"
              size="sm"
              disabled={!filePath || busy}
              onClick={() => void runFixedWidth(false)}
            >
              仅检测定长字节宽
            </UiButton>
            <UiButton
              variant="primary"
              size="sm"
              disabled={!filePath || busy}
              onClick={() => void runFixedWidth(true)}
            >
              检测并输出对齐文件
            </UiButton>
            <label className="flex items-center gap-1.5 text-[var(--muted-foreground)]">
              <input
                checked={fixedTruncate}
                onChange={(event) => setFixedTruncate(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>超长安全截断（不切碎汉字）</span>
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <select
              value={fixedConvertDir}
              onChange={(event) => setFixedConvertDir(event.target.value as FixedConvertDirection)}
              className="ot-select"
            >
              <option value="FIXED_TO_DELIMITED">定长 → 分隔符</option>
              <option value="DELIMITED_TO_FIXED">分隔符 → 定长</option>
            </select>
            <label className="flex items-center gap-1 text-[var(--muted-foreground)]">
              <input
                checked={fixedConvertHeader}
                onChange={(event) => setFixedConvertHeader(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>含表头</span>
            </label>
            <UiButton
              variant="secondary"
              size="sm"
              disabled={!filePath || busy}
              onClick={() => void runFixedConvert()}
            >
              执行互转
            </UiButton>
          </div>
        </div>

        {fixedReport && (
          <div className="ot-tile flex flex-wrap items-center gap-3 px-3 py-2 font-mono text-[11px] tabular">
            <span>期望行宽 {fixedReport.expectedLineBytes}B</span>
            <span>合格 {fixedReport.validLines}</span>
            <span className="text-[var(--warning)]">偏短 {fixedReport.shortLines}</span>
            <span className="text-[var(--destructive)]">偏长 {fixedReport.longLines}</span>
            {fixedReport.outputPath && (
              <span className="text-[var(--success)]">已修复 {fixedReport.fixedLines} 行</span>
            )}
          </div>
        )}
      </section>
    </div>
  )
}
