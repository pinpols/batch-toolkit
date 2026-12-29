import { useLayoutEffect, useRef, useState } from 'react'
import { Combine, Scissors } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { formatBytes } from '@/lib/format'
import {
  createTaskId,
  mergeFiles,
  pickLocalDirectory,
  pickMultipleFiles,
  pickSavePath,
  splitFile,
} from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type { MergeReport, SplitReport, TaskProgress } from '@/types/toolkit'

export interface TransformSplitTabProps {
  filePath: string
  fileVersion?: number
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** 拆分与合并页签：按行数分片并生成 .chk，按顺序合并多文件并跳过重复表头。 */
export function TransformSplitTab({
  filePath,
  fileVersion = 0,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: TransformSplitTabProps) {
  const [splitReport, setSplitReport] = useState<SplitReport | null>(null)
  const [mergeReport, setMergeReport] = useState<MergeReport | null>(null)
  const [splitMaxLines, setSplitMaxLines] = useState(100000)
  const [splitPreserveHeader, setSplitPreserveHeader] = useState(true)
  const [splitGenChk, setSplitGenChk] = useState(true)
  const [mergeSkipHeaders, setMergeSkipHeaders] = useState(true)
  const [mergeGenChk, setMergeGenChk] = useState(true)
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setSplitReport(null)
  }
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)
  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
  }, [busy, filePath])

  async function runStreamTask(
    prefix: string,
    label: string,
    inputPath: string | null,
    scope: { requestPath: string; requestVersion: number } | null,
    runner: (taskId: string, onProgress: (p: TaskProgress) => void) => Promise<string>,
    outputPath?: string | null,
  ) {
    const taskId = createTaskId(prefix)
    onTaskStart(taskId, label, inputPath)
    let outcome: TaskOutcome = { status: 'error', summary: `${label}未完成` }
    try {
      const summary = await runner(taskId, (p) => onTaskProgress(taskId, p))
      outcome = { status: 'success', summary, ...(outputPath !== undefined ? { outputPath } : {}) }
      if (
        !scope ||
        (isVersionCurrent(scope.requestVersion) && filePathRef.current === scope.requestPath)
      ) {
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (
        !scope ||
        (isVersionCurrent(scope.requestVersion) && filePathRef.current === scope.requestPath)
      ) {
        onNotify('error', String(e))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runSplit() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const outDir = await pickLocalDirectory()
    if (!outDir) return
    if (
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== requestPath ||
      busyRef.current
    ) {
      return
    }
    setSplitReport(null)
    await runStreamTask(
      'split',
      '正在流式分片大文件…',
      requestPath,
      { requestPath, requestVersion },
      async (taskId, onProgress) => {
        const res = await splitFile(
          taskId,
          requestPath,
          {
            outputDir: outDir,
            maxLines: Math.max(1, Number(splitMaxLines) || 100000),
            maxBytes: null,
            preserveHeader: splitPreserveHeader,
            generateChk: splitGenChk,
          },
          onProgress,
        )
        if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
          setSplitReport(res)
        }
        return `分片完成：共生成 ${res.shardCount} 个分片`
      },
      outDir,
    )
  }

  async function runMerge() {
    if (busy) return
    const inputs = await pickMultipleFiles()
    if (inputs.length < 2) {
      onNotify('error', '请至少选择 2 个要合并的文件')
      return
    }
    const out = await pickSavePath('merged.csv')
    if (!out || busyRef.current) return
    setMergeReport(null)
    await runStreamTask(
      'merge',
      `正在流式合并 ${inputs.length} 个文件…`,
      inputs[0],
      null,
      async (taskId, onProgress) => {
        const res = await mergeFiles(
          taskId,
          {
            inputPaths: inputs,
            outputPath: out,
            skipSubsequentHeaders: mergeSkipHeaders,
            generateChk: mergeGenChk,
          },
          onProgress,
        )
        setMergeReport(res)
        return `合并完成：共 ${res.totalLines.toLocaleString()} 行（${formatBytes(res.totalBytes)}）`
      },
      out,
    )
  }

  return (
    <div className="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
      <section className="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div>
          <div className="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
            <div className="min-w-0">
              <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                大文件拆分
              </h2>
              <p className="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                按指定行数拆成多个小文件，可自动带表头和 .chk
              </p>
            </div>
            <UiButton
              size="sm"
              className="w-28 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath}
              onClick={() => void runSplit()}
            >
              <Scissors className="h-3.5 w-3.5" /> 开始拆分
            </UiButton>
          </div>
          <div className="flex flex-wrap items-center gap-3 text-xs">
            <label className="inline-flex items-center gap-2">
              <span className="text-[var(--muted-foreground)]">每片行数</span>
              <input
                value={splitMaxLines}
                onChange={(event) => setSplitMaxLines(Number(event.target.value))}
                type="number"
                min="1"
                className="ot-input w-28 tabular"
              />
            </label>
            <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input
                checked={splitPreserveHeader}
                onChange={(event) => setSplitPreserveHeader(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>保留表头</span>
            </label>
            <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input
                checked={splitGenChk}
                onChange={(event) => setSplitGenChk(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>自动生成 .chk</span>
            </label>
          </div>
        </div>
        {splitReport && (
          <div className="mt-3 font-mono text-[11px] text-[var(--success)]">
            已切分为 {splitReport.shardCount} 个分片（总计 {splitReport.totalLines.toLocaleString()}{' '}
            行）
          </div>
        )}
      </section>

      <section className="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div>
          <div className="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
            <div className="min-w-0">
              <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                多文件合并
              </h2>
              <p className="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                按顺序合并多个文件，自动跳过重复表头并生成 .chk
              </p>
            </div>
            <UiButton
              size="sm"
              className="w-28 shrink-0 whitespace-nowrap"
              disabled={busy}
              onClick={() => void runMerge()}
            >
              <Combine className="h-3.5 w-3.5" /> 选择合并
            </UiButton>
          </div>
          <div className="flex flex-wrap items-center gap-3 text-xs">
            <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input
                checked={mergeSkipHeaders}
                onChange={(event) => setMergeSkipHeaders(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>跳过后续文件表头</span>
            </label>
            <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input
                checked={mergeGenChk}
                onChange={(event) => setMergeGenChk(event.target.checked)}
                type="checkbox"
                className="accent-[var(--primary)]"
              />
              <span>合并后生成 .chk</span>
            </label>
          </div>
        </div>
        {mergeReport && (
          <div className="mt-3 font-mono text-[11px] text-[var(--success)]">
            已合并 {mergeReport.inputCount} 个文件 → {mergeReport.totalLines.toLocaleString()} 行
          </div>
        )}
      </section>
    </div>
  )
}
