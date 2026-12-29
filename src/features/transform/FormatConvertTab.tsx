import { useLayoutEffect, useRef, useState } from 'react'
import { ArrowLeftRight, Binary, Braces, Eye, Plus, Trash2 } from 'lucide-react'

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
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, pickSavePath, revealInFolder } from '@/lib/ipc'
import { convertBinFixed, csvToJson, jsonToCsv, previewHexDump } from '@/lib/ipcOps'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type {
  BinFixedConvertReport,
  BinFixedDirection,
  ByteWidthEncoding,
  CsvToJsonReport,
  FixedFieldSpec,
  HexDumpReport,
  JsonToCsvReport,
} from '@/types/ops'
import type { TaskProgress } from '@/types/toolkit'

export interface FormatConvertTabProps {
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** JSON 与 .bin 互转页签：JSON/JSONL↔CSV、无换行定长 .bin/.dat 互转与 Hex 预览。 */
export function FormatConvertTab({
  filePath,
  fileVersion = 0,
  delimiter,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: FormatConvertTabProps) {
  // 1. JSON / JSONL ↔ CSV
  const [jsonFlatten, setJsonFlatten] = useState(true)
  const [jsonWriteHeader, setJsonWriteHeader] = useState(true)
  const [csvHasHeader, setCsvHasHeader] = useState(true)
  const [csvOutputArray, setCsvOutputArray] = useState(false)
  const [csvInferTypes, setCsvInferTypes] = useState(true)
  const [jsonToCsvReport, setJsonToCsvReport] = useState<JsonToCsvReport | null>(null)
  const [csvToJsonReport, setCsvToJsonReport] = useState<CsvToJsonReport | null>(null)

  // 2. 无换行纯定长 .bin/.dat ↔ 分隔符 + Hex 预览
  const [binDirection, setBinDirection] = useState<BinFixedDirection>('BIN_TO_DELIMITED')
  const [binEncoding, setBinEncoding] = useState<ByteWidthEncoding>('GBK')
  const [binHasHeader, setBinHasHeader] = useState(true)
  const [binFields, setBinFields] = useState<FixedFieldSpec[]>(createDefaultFixedFields)
  const [binReport, setBinReport] = useState<BinFixedConvertReport | null>(null)

  const [hexOffset, setHexOffset] = useState(0)
  const [hexReport, setHexReport] = useState<HexDumpReport | null>(null)
  const [hexLoading, setHexLoading] = useState(false)
  const hexRequestSeqRef = useRef(0)
  const currentFilePathRef = useRef(filePath)
  const busyRef = useRef(busy)

  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setJsonToCsvReport(null)
    setCsvToJsonReport(null)
    setBinReport(null)
    setHexReport(null)
    setHexOffset(0)
    setHexLoading(false)
  }

  useLayoutEffect(() => {
    currentFilePathRef.current = filePath
    busyRef.current = busy
  }, [busy, filePath])

  const isScopeActive = (path: string, version: number) =>
    isVersionCurrent(version) && currentFilePathRef.current === path

  const addBinField = () => setBinFields(appendFixedField)
  const removeBinField = (idx: number) => setBinFields((prev) => removeFixedFieldAt(prev, idx))
  const updateBinField = (idx: number, patch: Partial<FixedFieldSpec>) =>
    setBinFields((prev) => patchFixedFieldAt(prev, idx, patch))

  async function runJsonToCsv() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const out = await pickSavePath(`${deriveSiblingPath(requestPath, 'from_json')}.csv`)
    if (!out || !isScopeActive(requestPath, requestVersion) || busyRef.current) return
    setJsonToCsvReport(null)
    const taskId = createTaskId('json2csv')
    onTaskStart(taskId, '正在流式转换 JSON/JSONL → CSV…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: 'JSON 转 CSV 未完成' }
    try {
      const res = await jsonToCsv(
        taskId,
        requestPath,
        out,
        {
          delimiter: delimiter || ',',
          flattenNested: jsonFlatten,
          writeHeader: jsonWriteHeader,
          inferRows: 2000,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const summary = `转换完成（${res.detectedFormat} → CSV）：写入 ${res.writtenRows} 行，${res.columns.length} 列`
      outcome = { status: 'success', summary, outputPath: out }
      if (isScopeActive(requestPath, requestVersion)) {
        setJsonToCsvReport(res)
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (isScopeActive(requestPath, requestVersion)) onNotify('error', String(e))
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runCsvToJson() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const ext = csvOutputArray ? 'json' : 'jsonl'
    const out = await pickSavePath(`${deriveSiblingPath(requestPath, 'from_csv')}.${ext}`)
    if (!out || !isScopeActive(requestPath, requestVersion) || busyRef.current) return
    setCsvToJsonReport(null)
    const taskId = createTaskId('csv2json')
    onTaskStart(taskId, `正在流式转换 CSV → ${ext.toUpperCase()}…`, requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: 'CSV 转 JSON 未完成' }
    try {
      const res = await csvToJson(
        taskId,
        requestPath,
        out,
        {
          delimiter: delimiter || ',',
          csvQuoted: true,
          hasHeader: csvHasHeader,
          outputArray: csvOutputArray,
          inferTypes: csvInferTypes,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const summary = `转换完成（CSV → ${res.outputFormat}）：写入 ${res.writtenRecords} 条记录`
      outcome = { status: 'success', summary, outputPath: out }
      if (isScopeActive(requestPath, requestVersion)) {
        setCsvToJsonReport(res)
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (isScopeActive(requestPath, requestVersion)) onNotify('error', String(e))
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runBinConvert() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const suffix = binDirection === 'BIN_TO_DELIMITED' ? 'from_bin.csv' : 'fixed.bin'
    const out = await pickSavePath(`${deriveSiblingPath(requestPath, suffix)}`)
    if (!out || !isScopeActive(requestPath, requestVersion) || busyRef.current) return
    setBinReport(null)
    const taskId = createTaskId('bin_convert')
    onTaskStart(taskId, '正在流式执行无换行 .bin 定长与分隔符互转…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '.bin 互转未完成' }
    try {
      const res = await convertBinFixed(
        taskId,
        requestPath,
        out,
        {
          direction: binDirection,
          fields: sanitizeFixedFields(binFields),
          delimiter: delimiter || ',',
          encoding: binEncoding,
          csvQuoted: true,
          hasHeader: binHasHeader,
          trimPadding: true,
        },
        (p) => onTaskProgress(taskId, p),
      )
      const summary = `互转完成（每条 ${res.recordByteWidth}B）：处理 ${res.processedRecords} 条记录${
        res.trailingPartialBytes > 0 ? `，尾部余留 ${res.trailingPartialBytes}B` : ''
      }`
      outcome = { status: 'success', summary, outputPath: out }
      if (isScopeActive(requestPath, requestVersion)) {
        setBinReport(res)
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (isScopeActive(requestPath, requestVersion)) onNotify('error', String(e))
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runHexPreview(targetOffset?: number) {
    if (!filePath || hexLoading) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const nextOffset = Math.max(0, targetOffset !== undefined ? targetOffset : hexOffset)
    const seq = hexRequestSeqRef.current + 1
    hexRequestSeqRef.current = seq
    setHexOffset(nextOffset)
    setHexLoading(true)
    try {
      const res = await previewHexDump(requestPath, nextOffset, 256)
      if (seq !== hexRequestSeqRef.current || !isScopeActive(requestPath, requestVersion)) return
      setHexReport(res)
    } catch (e) {
      if (seq === hexRequestSeqRef.current && isScopeActive(requestPath, requestVersion)) {
        onNotify('error', String(e))
      }
    } finally {
      if (seq === hexRequestSeqRef.current && isScopeActive(requestPath, requestVersion)) {
        setHexLoading(false)
      }
    }
  }

  return (
    <div className="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
      {/* 1. JSON / JSONL ↔ CSV 互转 */}
      <section className="ot-card col-span-1 flex flex-col gap-3 p-4 lg:col-span-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Braces className="h-4 w-4 text-[var(--primary)]" />
            <h3 className="text-[13px] font-semibold">JSON / JSONL ↔ CSV 流式互转</h3>
          </div>
          <UiBadge tone="primary">嵌套扁平化 · O(单行) 内存</UiBadge>
        </div>

        <div className="grid grid-cols-1 gap-3 text-[12px] @xl:grid-cols-2">
          {/* JSON -> CSV */}
          <div className="ot-tile flex flex-col gap-2.5">
            <div className="font-medium text-[var(--foreground)]">JSON / JSONL → CSV</div>
            <p className="text-[11px] text-[var(--muted-foreground)]">
              自动识别 JSONL 或 JSON 数组，支持嵌套对象按点号（a.b）扁平化并自动推断列头。
            </p>
            <div className="flex flex-wrap items-center gap-3">
              <label className="flex items-center gap-1.5">
                <input
                  checked={jsonFlatten}
                  onChange={(event) => setJsonFlatten(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>嵌套对象扁平化</span>
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  checked={jsonWriteHeader}
                  onChange={(event) => setJsonWriteHeader(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>输出表头</span>
              </label>
            </div>
            <div className="flex items-center justify-between gap-2 pt-1">
              <UiButton
                variant="primary"
                size="sm"
                disabled={!filePath || busy}
                onClick={() => void runJsonToCsv()}
              >
                <ArrowLeftRight className="h-3.5 w-3.5" />
                转为 CSV
              </UiButton>
              {jsonToCsvReport && (
                <button
                  type="button"
                  className="cursor-pointer font-mono text-[11px] text-[var(--primary)] tabular hover:underline"
                  onClick={() => void revealInFolder(jsonToCsvReport.outputPath)}
                >
                  {jsonToCsvReport.writtenRows} 行 · {jsonToCsvReport.columns.length} 列（定位）
                </button>
              )}
            </div>
          </div>

          {/* CSV -> JSON */}
          <div className="ot-tile flex flex-col gap-2.5">
            <div className="font-medium text-[var(--foreground)]">
              CSV / 分隔符 → JSONL / JSON 数组
            </div>
            <p className="text-[11px] text-[var(--muted-foreground)]">
              按当前分隔符流式导出 JSONL（大文件推荐）或 JSON 数组，保留带前导零编号为字符串。
            </p>
            <div className="flex flex-wrap items-center gap-3">
              <label className="flex items-center gap-1.5">
                <input
                  checked={csvHasHeader}
                  onChange={(event) => setCsvHasHeader(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>首行为字段名</span>
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  checked={csvInferTypes}
                  onChange={(event) => setCsvInferTypes(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>推断数字/布尔</span>
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  checked={csvOutputArray}
                  onChange={(event) => setCsvOutputArray(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>输出 JSON 数组</span>
              </label>
            </div>
            <div className="flex items-center justify-between gap-2 pt-1">
              <UiButton
                variant="primary"
                size="sm"
                disabled={!filePath || busy}
                onClick={() => void runCsvToJson()}
              >
                <ArrowLeftRight className="h-3.5 w-3.5" />
                转为 {csvOutputArray ? 'JSON 数组' : 'JSONL'}
              </UiButton>
              {csvToJsonReport && (
                <button
                  type="button"
                  className="cursor-pointer font-mono text-[11px] text-[var(--primary)] tabular hover:underline"
                  onClick={() => void revealInFolder(csvToJsonReport.outputPath)}
                >
                  {csvToJsonReport.writtenRecords} 条（定位）
                </button>
              )}
            </div>
          </div>
        </div>
      </section>

      {/* 2. 无换行纯定长 .bin/.dat ↔ 分隔符互转 + 十六进制 Hex 预览 */}
      <section className="ot-card col-span-1 flex flex-col gap-3 p-4 lg:col-span-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Binary className="h-4 w-4 text-[var(--primary)]" />
            <h3 className="text-[13px] font-semibold">
              无换行纯定长 .bin/.dat 互转 &amp; 十六进制 Hex 预览
            </h3>
          </div>
          <div className="flex items-center gap-2 text-xs">
            <select
              value={binEncoding}
              onChange={(event) => setBinEncoding(event.target.value as ByteWidthEncoding)}
              className="ot-select h-7"
            >
              <option value="GBK">GBK / GB18030（中文 2B）</option>
              <option value="UTF8">UTF-8（中文 3B）</option>
            </select>
            <UiButton variant="secondary" size="sm" onClick={addBinField}>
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
              {binFields.map((f, idx) => (
                <tr key={idx} className="border-t border-[var(--border)]/60">
                  <td className="px-2 py-1.5">
                    <input
                      value={f.name}
                      onChange={(event) => updateBinField(idx, { name: event.target.value })}
                      type="text"
                      className="ot-input h-7 w-full font-mono text-[12px]"
                    />
                  </td>
                  <td className="w-28 px-2 py-1.5">
                    <input
                      value={f.width}
                      onChange={(event) =>
                        updateBinField(idx, { width: Number(event.target.value) })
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
                        updateBinField(idx, {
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
                      onChange={(event) => updateBinField(idx, { padChar: event.target.value })}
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
                      onClick={() => removeBinField(idx)}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <div className="flex flex-wrap items-center gap-2">
            <select
              value={binDirection}
              onChange={(event) => setBinDirection(event.target.value as BinFixedDirection)}
              className="ot-select h-7"
            >
              <option value="BIN_TO_DELIMITED">无换行 .bin/.dat → 分隔符 CSV</option>
              <option value="DELIMITED_TO_BIN">分隔符 CSV → 无换行 .bin/.dat</option>
            </select>
            <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 text-[var(--muted-foreground)]">
              <input
                checked={binHasHeader}
                onChange={(event) => setBinHasHeader(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>含表头</span>
            </label>
            <UiButton
              variant="primary"
              size="sm"
              disabled={!filePath || busy}
              onClick={() => void runBinConvert()}
            >
              执行 .bin 互转
            </UiButton>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <label className="flex items-center gap-1 text-[var(--muted-foreground)]">
              <span>偏移(B)</span>
              <input
                value={hexOffset}
                onChange={(event) => setHexOffset(Number(event.target.value))}
                type="number"
                min="0"
                step="256"
                className="ot-input h-7 w-24 font-mono text-[12px] tabular"
              />
            </label>
            <UiButton
              variant="secondary"
              size="sm"
              disabled={!filePath || hexLoading}
              onClick={() => void runHexPreview()}
            >
              <Eye className="h-3.5 w-3.5" />
              Hex 预览
            </UiButton>
            {hexReport && (
              <UiButton
                variant="ghost"
                size="sm"
                disabled={hexLoading || hexOffset <= 0}
                onClick={() => void runHexPreview(hexOffset - 256)}
              >
                -256B
              </UiButton>
            )}
            {hexReport && (
              <UiButton
                variant="ghost"
                size="sm"
                disabled={hexLoading || hexOffset + 256 >= hexReport.fileSizeBytes}
                onClick={() => void runHexPreview(hexOffset + 256)}
              >
                +256B
              </UiButton>
            )}
          </div>
        </div>

        {binReport && (
          <div className="ot-tile flex flex-wrap items-center justify-between gap-2 px-3 py-2 font-mono text-[11px] tabular">
            <span>
              单条 {binReport.recordByteWidth}B · 处理 {binReport.processedRecords} 条 · 耗时{' '}
              {binReport.elapsedMs}ms
            </span>
            <button
              type="button"
              className="cursor-pointer text-[var(--primary)] hover:underline"
              onClick={() => void revealInFolder(binReport.outputPath)}
            >
              定位输出文件
            </button>
          </div>
        )}

        {hexReport && (
          <div className="ot-tile flex flex-col gap-2">
            <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] text-[var(--muted-foreground)] tabular">
              <span>魔数识别：{hexReport.magicHint}</span>
              <span>
                总大小 {formatBytes(hexReport.fileSizeBytes)} · 展示偏移 {hexReport.startOffset} 起{' '}
                {hexReport.bytesRead}B
              </span>
            </div>
            <div className="max-h-56 overflow-auto rounded-md bg-[var(--background)] p-2.5 font-mono text-[11px] leading-relaxed">
              {hexReport.rows.map((r) => (
                <div key={r.offset} className="flex gap-4 whitespace-pre">
                  <span className="text-[var(--muted-foreground)]">{r.offsetHex}</span>
                  <span className="flex-1 text-[var(--foreground)]">
                    {r.hexBytes.padEnd(47, ' ')}
                  </span>
                  <span className="text-[var(--primary)]">{r.asciiPreview}</span>
                </div>
              ))}
            </div>
          </div>
        )}
      </section>
    </div>
  )
}
