import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  ArrowDownToLine,
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  Ruler,
  Search,
  Table2,
  Terminal,
} from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { formatDuration, parseDelimitedRow } from '@/lib/format'
import { createTaskId, pickSavePath, previewLines, previewTail, searchFile } from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type { FilePreview, FileSearchReport, TaskProgress } from '@/types/toolkit'

const PAGE_SIZE = 50

export interface ExplorePanelProps {
  filePath: string
  fileVersion?: number
  delimiter: string
  highlightLine: number | null
  highlightSeq?: number
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

type ViewMode = 'raw' | 'table' | 'ruler'

function sliceFixedLine(line: string, widths: number[]): string[] {
  if (widths.length === 0) return [line]
  const out: string[] = []
  let offset = 0
  for (const width of widths) {
    out.push(line.slice(offset, offset + width))
    offset += width
  }
  if (offset < line.length) {
    out.push(line.slice(offset))
  }
  return out
}

/** 大文件浏览与检索：原文 / 表格 / 定长标尺预览、分页、尾部直达与流式搜索。 */
export function ExplorePanel({
  filePath,
  fileVersion = 0,
  delimiter,
  highlightLine,
  highlightSeq = 0,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: ExplorePanelProps) {
  const [startLine, setStartLine] = useState(1)
  const [viewMode, setViewMode] = useState<ViewMode>('raw')
  const [tableFirstRowHeader, setTableFirstRowHeader] = useState(true)
  const [rulerWidthsRaw, setRulerWidthsRaw] = useState('12,10,10,16')
  const [preview, setPreview] = useState<FilePreview | null>(null)
  const [activeHighlight, setActiveHighlight] = useState<number | null>(null)
  const [searchQuery, setSearchQuery] = useState('')
  const [searchCol, setSearchCol] = useState('')
  const [caseSensitive, setCaseSensitive] = useState(false)
  const [searchReport, setSearchReport] = useState<FileSearchReport | null>(null)
  const fileScopeKey = buildFileScopeKey(filePath, fileVersion)
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(fileScopeKey)
  const [initialJump, setInitialJump] = useState<{ scopeKey: string; line: number } | null>(() =>
    highlightLine != null && filePath ? { scopeKey: fileScopeKey, line: highlightLine } : null,
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    // 任意文件路径切换、重开或清空均立即清理旧预览、搜索结果、高亮、初始跳行目标与起始页
    setInitialJump(null)
    setSearchReport(null)
    setPreview(null)
    setActiveHighlight(null)
    setStartLine(1)
  }

  const previewRequestSeqRef = useRef(0)
  const searchRequestSeqRef = useRef(0)
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)
  const onNotifyRef = useRef(onNotify)
  const highlightToken = highlightLine != null ? `${highlightLine}:${highlightSeq}` : ''
  const previousHighlightTokenRef = useRef(highlightToken)

  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
    onNotifyRef.current = onNotify
  }, [busy, filePath, onNotify])

  const rulerWidths = useMemo(
    () =>
      rulerWidthsRaw
        .split(',')
        .map((part) => Number(part.trim()))
        .filter((value) => Number.isFinite(value) && value > 0),
    [rulerWidthsRaw],
  )

  const rulerScaleHeader = useMemo(() => {
    const total = Math.max(
      48,
      rulerWidths.reduce((sum, width) => sum + width, 0),
    )
    let bar = ''
    for (let i = 0; i < total; i += 10) {
      const label = String(i)
      bar += label + '.'.repeat(Math.max(0, 10 - label.length))
    }
    return bar.slice(0, total)
  }, [rulerWidths])

  const tableRows = useMemo(() => {
    if (!preview) return []
    return preview.lines.map((line, index) => ({
      lineNumber: preview.startLine + index,
      cells: parseDelimitedRow(line, delimiter || ',', true),
    }))
  }, [preview, delimiter])

  const maxTableCols = useMemo(
    () => tableRows.reduce((max, row) => Math.max(max, row.cells.length), 0),
    [tableRows],
  )

  // 首行作为表头且位于第 1 页时，从数据体剔除首行，同时保留真实物理行号（2, 3, ...）
  const tableBodyRows = useMemo(() => {
    if (tableFirstRowHeader && preview?.startLine === 1) {
      return tableRows.slice(1)
    }
    return tableRows
  }, [tableFirstRowHeader, preview, tableRows])

  const loadPage = useCallback(
    (targetStart: number, highlight: number | null = null) => {
      const requestPath = filePath
      if (!requestPath) return
      const requestVersion = captureVersion()
      const seq = previewRequestSeqRef.current + 1
      previewRequestSeqRef.current = seq
      const safeStart = Math.max(1, targetStart)
      previewLines(requestPath, safeStart, PAGE_SIZE)
        .then((result) => {
          if (
            !isVersionCurrent(requestVersion) ||
            seq !== previewRequestSeqRef.current ||
            filePathRef.current !== requestPath
          ) {
            return
          }
          setPreview(result)
          setStartLine(safeStart)
          setActiveHighlight(highlight)
        })
        .catch((error: unknown) => {
          if (!isVersionCurrent(requestVersion) || seq !== previewRequestSeqRef.current) return
          onNotifyRef.current('error', String(error))
        })
    },
    [captureVersion, filePath, isVersionCurrent],
  )

  const loadTail = useCallback(() => {
    const requestPath = filePath
    if (!requestPath) return
    const requestVersion = captureVersion()
    const seq = previewRequestSeqRef.current + 1
    previewRequestSeqRef.current = seq
    previewTail(requestPath, PAGE_SIZE)
      .then((result) => {
        if (
          !isVersionCurrent(requestVersion) ||
          seq !== previewRequestSeqRef.current ||
          filePathRef.current !== requestPath
        ) {
          return
        }
        setPreview(result)
        setStartLine(result.startLine)
        setActiveHighlight(null)
      })
      .catch((error: unknown) => {
        if (!isVersionCurrent(requestVersion) || seq !== previewRequestSeqRef.current) return
        onNotifyRef.current('error', String(error))
      })
  }, [captureVersion, filePath, isVersionCurrent])

  // 文件挂载、切换或重开后加载首页；仅对首次挂载时的目标文件应用 initialJump，切文件后立即归零，同时兼容 StrictMode 双重挂载
  useEffect(() => {
    if (!filePath) {
      previewRequestSeqRef.current += 1
      return
    }
    if (initialJump && initialJump.scopeKey === fileScopeKey) {
      loadPage(Math.max(1, initialJump.line - 5), initialJump.line)
    } else {
      loadPage(1, null)
    }
    return () => {
      previewRequestSeqRef.current += 1
    }
  }, [filePath, fileScopeKey, initialJump, loadPage])

  // 点击预检异常行等外部跳转目标时加载其上下文并高亮（支持重复跳转同一物理行）
  useEffect(() => {
    if (previousHighlightTokenRef.current === highlightToken) return
    previousHighlightTokenRef.current = highlightToken
    if (highlightLine != null && filePath) {
      loadPage(Math.max(1, highlightLine - 5), highlightLine)
    }
  }, [highlightLine, highlightToken, filePath, loadPage])

  async function runSearch(withExport = false) {
    if (!filePath || !searchQuery.trim() || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const seq = searchRequestSeqRef.current + 1
    searchRequestSeqRef.current = seq
    let exportPath: string | null = null
    if (withExport) {
      exportPath = await pickSavePath('search-matches.txt')
      if (!exportPath) return
      if (
        !isVersionCurrent(requestVersion) ||
        seq !== searchRequestSeqRef.current ||
        filePathRef.current !== requestPath ||
        busyRef.current
      ) {
        return
      }
    }
    // 每次发起新一轮搜索立即清空旧命中列表，避免二次检索失败后残留过期结果
    setSearchReport(null)
    const taskId = createTaskId('search')
    onTaskStart(taskId, '正在流式检索大文件…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '流式检索未完成' }
    try {
      const col = searchCol.trim() ? Number(searchCol.trim()) : null
      const report = await searchFile(
        taskId,
        requestPath,
        {
          query: searchQuery,
          caseSensitive,
          columnIndex: col !== null && col >= 0 ? col : null,
          delimiter: delimiter || ',',
          csvQuoted: true,
          maxMatches: 100,
          exportPath,
        },
        (progress) => onTaskProgress(taskId, progress),
      )
      const summary = `检索完成：命中 ${report.totalMatches.toLocaleString()} 行（耗时 ${formatDuration(report.elapsedMs)}）`
      outcome = { status: 'success', summary, outputPath: report.exportedPath }
      if (
        !isVersionCurrent(requestVersion) ||
        seq !== searchRequestSeqRef.current ||
        filePathRef.current !== requestPath
      ) {
        return
      }
      setSearchReport(report)
      onNotify('info', summary)
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (
        isVersionCurrent(requestVersion) &&
        seq === searchRequestSeqRef.current &&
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
      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <label className="inline-flex items-center gap-1.5 text-xs text-[var(--muted-foreground)]">
              <span>起始行</span>
              <input
                type="number"
                min="1"
                value={startLine}
                onChange={(event) => setStartLine(Number(event.target.value) || 1)}
                className="ot-input h-7 w-24 tabular"
              />
            </label>
            <UiButton size="sm" disabled={!filePath} onClick={() => loadPage(startLine, null)}>
              跳转
            </UiButton>
            <UiButton
              size="sm"
              disabled={!filePath || startLine <= 1}
              onClick={() => loadPage(startLine - PAGE_SIZE, null)}
            >
              <ChevronLeft className="h-3.5 w-3.5" /> 上一页
            </UiButton>
            <UiButton
              size="sm"
              disabled={!filePath || !preview?.hasMore}
              onClick={() => loadPage(startLine + PAGE_SIZE, null)}
            >
              下一页 <ChevronRight className="h-3.5 w-3.5" />
            </UiButton>
            <UiButton size="sm" disabled={!filePath} onClick={loadTail}>
              <ArrowDownToLine className="h-3.5 w-3.5" /> 跳到末尾
            </UiButton>
          </div>

          <div className="flex items-center gap-1 rounded-lg bg-[var(--muted)] p-0.5">
            <button
              type="button"
              className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                viewMode === 'raw'
                  ? 'bg-[var(--card)] font-medium text-[var(--foreground)]'
                  : 'text-[var(--muted-foreground)]'
              }`}
              onClick={() => setViewMode('raw')}
            >
              <Terminal className="h-3 w-3" /> 原文
            </button>
            <button
              type="button"
              className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                viewMode === 'table'
                  ? 'bg-[var(--card)] font-medium text-[var(--foreground)]'
                  : 'text-[var(--muted-foreground)]'
              }`}
              onClick={() => setViewMode('table')}
            >
              <Table2 className="h-3 w-3" /> 表格
            </button>
            <button
              type="button"
              className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                viewMode === 'ruler'
                  ? 'bg-[var(--card)] font-medium text-[var(--foreground)]'
                  : 'text-[var(--muted-foreground)]'
              }`}
              onClick={() => setViewMode('ruler')}
            >
              <Ruler className="h-3 w-3" /> 标尺
            </button>
          </div>
        </div>

        {viewMode === 'table' && (
          <div className="mt-2.5 flex items-center gap-3 text-xs">
            <label className="inline-flex h-7 cursor-pointer items-center gap-1.5 text-[var(--muted-foreground)]">
              <input
                type="checkbox"
                checked={tableFirstRowHeader}
                onChange={(event) => setTableFirstRowHeader(event.target.checked)}
                className="accent-[var(--primary)]"
              />
              <span>首行作为表头展示（当前页第 1 行）</span>
            </label>
          </div>
        )}
        {viewMode === 'ruler' && (
          <div className="mt-2.5 flex items-center gap-2 text-xs">
            <span className="text-[var(--muted-foreground)]">每列宽度（用逗号隔开）</span>
            <input
              value={rulerWidthsRaw}
              onChange={(event) => setRulerWidthsRaw(event.target.value)}
              className="ot-input w-48"
              placeholder="例如 12,10,10,16"
            />
          </div>
        )}

        {preview && (
          <div className="mt-3 max-h-80 overflow-auto rounded-lg border border-[var(--border)]/70 bg-[var(--canvas)]/70 p-2">
            {viewMode === 'raw' && (
              <div className="font-mono text-xs leading-relaxed">
                {preview.lines.map((line, index) => {
                  const lineNumber = preview.startLine + index
                  return (
                    <div
                      key={lineNumber}
                      className={`flex gap-3 rounded px-1.5 py-0.5 ${
                        activeHighlight === lineNumber
                          ? 'bg-[var(--destructive)]/15 text-[var(--destructive)]'
                          : ''
                      }`}
                    >
                      <span className="w-14 shrink-0 select-none text-right tabular text-[var(--muted-foreground)]">
                        {lineNumber}
                      </span>
                      <span className="whitespace-pre">{line}</span>
                    </div>
                  )
                })}
              </div>
            )}
            {viewMode === 'ruler' && (
              <div className="font-mono text-xs leading-relaxed">
                <div className="sticky top-0 flex gap-3 border-b border-[var(--border)] bg-[var(--muted)] px-1.5 py-1 text-[11px] text-[var(--muted-foreground)]">
                  <span className="w-14 shrink-0 text-right">标尺</span>
                  <span className="whitespace-pre">{rulerScaleHeader}</span>
                </div>
                {preview.lines.map((line, index) => {
                  const lineNumber = preview.startLine + index
                  return (
                    <div
                      key={lineNumber}
                      className={`flex gap-3 rounded px-1.5 py-0.5 ${
                        activeHighlight === lineNumber ? 'bg-[var(--destructive)]/15' : ''
                      }`}
                    >
                      <span className="w-14 shrink-0 select-none text-right tabular text-[var(--muted-foreground)]">
                        {lineNumber}
                      </span>
                      <span className="whitespace-pre">
                        {sliceFixedLine(line, rulerWidths).map((segment, segmentIndex) => (
                          <span
                            key={segmentIndex}
                            className={`border-r border-[var(--primary)]/35 px-0.5 ${
                              segmentIndex % 2 === 0 ? 'bg-[var(--primary)]/8' : ''
                            }`}
                          >
                            {segment}
                          </span>
                        ))}
                      </span>
                    </div>
                  )
                })}
              </div>
            )}
            {viewMode === 'table' && (
              <table className="w-full border-collapse text-left font-mono text-xs">
                <thead className="sticky top-0 bg-[var(--muted)]">
                  <tr className="border-b border-[var(--border)] text-[11px] text-[var(--muted-foreground)]">
                    <th className="w-12 py-1.5 pr-3 text-right font-medium">#</th>
                    {Array.from({ length: maxTableCols }, (_, index) => index + 1).map((colIdx) => (
                      <th key={colIdx} className="whitespace-nowrap px-2 py-1.5 font-medium">
                        {tableFirstRowHeader &&
                        preview.startLine === 1 &&
                        tableRows[0]?.cells[colIdx - 1] ? (
                          <>
                            {tableRows[0].cells[colIdx - 1]}
                            <span className="ml-1 text-[11px] opacity-60">#{colIdx}</span>
                          </>
                        ) : (
                          <>列 {colIdx}</>
                        )}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {tableBodyRows.map((row) => (
                    <tr
                      key={row.lineNumber}
                      className={`border-b border-[var(--border)]/50 ${
                        activeHighlight === row.lineNumber ? 'bg-[var(--destructive)]/15' : ''
                      }`}
                    >
                      <td className="w-12 py-1 pr-3 text-right tabular text-[var(--muted-foreground)]">
                        {row.lineNumber}
                      </td>
                      {row.cells.map((cell, cellIndex) => (
                        <td key={cellIndex} className="whitespace-nowrap px-2 py-1">
                          {cell}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        )}
      </section>

      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              全文内容搜索
            </h2>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              按关键字在整行或指定列中快速查找，并可将匹配行另存导出
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <UiButton
              variant="primary"
              size="sm"
              className="w-24 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath || !searchQuery.trim()}
              onClick={() => void runSearch(false)}
            >
              <Search className="h-3.5 w-3.5" /> 搜索
            </UiButton>
            <UiButton
              size="sm"
              className="w-24 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath || !searchQuery.trim()}
              onClick={() => void runSearch(true)}
            >
              <Download className="h-3.5 w-3.5" /> 搜索导出
            </UiButton>
          </div>
        </div>

        <div className="mb-3 flex flex-wrap items-end gap-3">
          <label className="flex min-w-48 flex-1 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>搜索关键词</span>
            <input
              value={searchQuery}
              onChange={(event) => setSearchQuery(event.target.value)}
              onKeyUp={(event) => {
                if (event.key === 'Enter') void runSearch(false)
              }}
              className="ot-input w-full"
              placeholder="输入订单号 / 卡号 / 关键字"
            />
          </label>
          <label className="flex w-32 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>仅查指定列（从 0 起）</span>
            <input
              value={searchCol}
              onChange={(event) => setSearchCol(event.target.value)}
              className="ot-input w-full"
              placeholder="默认整行"
            />
          </label>
          <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 text-xs">
            <input
              type="checkbox"
              checked={caseSensitive}
              onChange={(event) => setCaseSensitive(event.target.checked)}
              className="accent-[var(--primary)]"
            />
            <span>区分大小写</span>
          </label>
        </div>

        {searchReport && (
          <div className="flex flex-col gap-2">
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <UiBadge tone="primary">命中 {searchReport.totalMatches.toLocaleString()} 行</UiBadge>
              <span className="font-mono text-[11px] tabular text-[var(--muted-foreground)]">
                已扫 {searchReport.scannedLines.toLocaleString()} 行 ·{' '}
                {formatDuration(searchReport.elapsedMs)}
              </span>
            </div>
            {searchReport.matches.length > 0 && (
              <div className="max-h-52 overflow-auto">
                {searchReport.matches.map((match) => (
                  <div
                    key={match.lineNumber}
                    className="flex items-center gap-3 border-b border-[var(--border)]/50 py-1 text-xs"
                  >
                    <button
                      type="button"
                      className="inline-flex shrink-0 items-center gap-1 font-mono tabular text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                      onClick={() => loadPage(Math.max(1, match.lineNumber - 5), match.lineNumber)}
                    >
                      #{match.lineNumber} <ExternalLink className="h-3 w-3" />
                    </button>
                    <span className="truncate font-mono text-[var(--foreground)]">
                      {match.preview}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </section>
    </div>
  )
}
