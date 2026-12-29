import { useLayoutEffect, useRef, useState } from 'react'
import { Eraser, FileArchive, FileSliders, Languages } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import {
  cleanFile,
  compressGzip,
  createTaskId,
  decompressGzip,
  detectEncoding,
  normalizeFile,
  pickSavePath,
  transcodeFile,
} from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type {
  CleanFileReport,
  GzipTransformReport,
  NormalizeReport,
  SourceEncoding,
  TargetLineEnding,
  TaskProgress,
  TranscodeReport,
} from '@/types/toolkit'

export interface TransformCleanTabProps {
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

const ENCODING_OPTIONS: Array<[SourceEncoding, string]> = [
  ['AUTO', '自动探测'],
  ['GB18030', 'GB18030'],
  ['GBK', 'GBK'],
  ['UTF16_LE', 'UTF-16LE'],
  ['UTF16_BE', 'UTF-16BE'],
  ['WINDOWS1252', 'Windows-1252'],
]

/** 基础清洗与转码页签：坏行剥离、BOM/换行规范化、编码转换与 gzip 压缩解压。 */
export function TransformCleanTab({
  filePath,
  fileVersion = 0,
  delimiter,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: TransformCleanTabProps) {
  const [cleanReport, setCleanReport] = useState<CleanFileReport | null>(null)
  const [normalizeReport, setNormalizeReport] = useState<NormalizeReport | null>(null)
  const [transcodeReport, setTranscodeReport] = useState<TranscodeReport | null>(null)
  const [gzipTransformReport, setGzipTransformReport] = useState<GzipTransformReport | null>(null)
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setCleanReport(null)
    setNormalizeReport(null)
    setTranscodeReport(null)
    setGzipTransformReport(null)
  }
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)
  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
  }, [busy, filePath])
  const [targetEol, setTargetEol] = useState<TargetLineEnding>('LF')
  const [stripBom, setStripBom] = useState(true)
  const [sourceEncoding, setSourceEncoding] = useState<SourceEncoding>('AUTO')
  const [transcodeGenChk, setTranscodeGenChk] = useState(true)
  const [gzipGenChk, setGzipGenChk] = useState(true)

  async function handleDetectEncoding() {
    if (!filePath) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    try {
      const res = await detectEncoding(requestPath)
      if (!isVersionCurrent(requestVersion) || filePathRef.current !== requestPath) return
      onNotify(
        'info',
        `字符集探测结果：${res.detected}（${res.hasBom ? '含 BOM' : '无 BOM'}，置信度 ${res.confidence}）`,
      )
    } catch (e) {
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        onNotify('error', String(e))
      }
    }
  }

  async function runStreamTask(
    prefix: string,
    label: string,
    requestPath: string,
    requestVersion: number,
    runner: (taskId: string, onProgress: (p: TaskProgress) => void) => Promise<string>,
    outputPath?: string | null,
  ) {
    const taskId = createTaskId(prefix)
    onTaskStart(taskId, label, requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: `${label}未完成` }
    try {
      const summary = await runner(taskId, (p) => onTaskProgress(taskId, p))
      outcome = { status: 'success', summary, ...(outputPath !== undefined ? { outputPath } : {}) }
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        onNotify('info', summary)
      }
    } catch (e) {
      outcome = taskOutcomeFromError(e)
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        onNotify('error', String(e))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runTranscode() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const out = await pickSavePath(deriveSiblingPath(requestPath, 'utf8'))
    if (!out) return
    if (
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== requestPath ||
      busyRef.current
    ) {
      return
    }
    setTranscodeReport(null)
    await runStreamTask(
      'transcode',
      '正在流式转码为 UTF-8…',
      requestPath,
      requestVersion,
      async (taskId, onProgress) => {
        const res = await transcodeFile(
          taskId,
          requestPath,
          {
            outputPath: out,
            sourceEncoding,
            targetLineEnding: targetEol,
            stripUtf8Bom: true,
            generateChk: transcodeGenChk,
          },
          onProgress,
        )
        if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
          setTranscodeReport(res)
        }
        return `转码完成（${res.detectedEncoding} → UTF-8，写出 ${formatBytes(res.bytesWritten)}）`
      },
      out,
    )
  }

  async function runGzip(decompress: boolean) {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const defaultOut = decompress
      ? requestPath.replace(/\.gz$/i, '') || 'decompressed.csv'
      : `${requestPath}.gz`
    const out = await pickSavePath(defaultOut)
    if (!out) return
    if (
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== requestPath ||
      busyRef.current
    ) {
      return
    }
    setGzipTransformReport(null)
    await runStreamTask(
      decompress ? 'gunzip' : 'gzip',
      decompress ? '正在流式解压 .gz…' : '正在流式压缩为 .gz…',
      requestPath,
      requestVersion,
      async (taskId, onProgress) => {
        const res = decompress
          ? await decompressGzip(taskId, requestPath, out, gzipGenChk, onProgress)
          : await compressGzip(taskId, requestPath, out, gzipGenChk, onProgress)
        if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
          setGzipTransformReport(res)
        }
        return `${decompress ? '解压' : '压缩'}完成：${formatBytes(res.inputBytes)} → ${formatBytes(res.outputBytes)}`
      },
      out,
    )
  }

  async function runClean() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const cleanOut = deriveSiblingPath(requestPath, 'clean')
    const badOut = deriveSiblingPath(requestPath, 'bad')
    setCleanReport(null)
    await runStreamTask(
      'clean',
      '正在流式剥离坏行…',
      requestPath,
      requestVersion,
      async (taskId, onProgress) => {
        const res = await cleanFile(
          taskId,
          requestPath,
          cleanOut,
          badOut,
          {
            delimiter: delimiter ? delimiter[0] : ',',
            csvQuoted: true,
            fixedByteWidth: null,
            maxIssues: 50,
            skipHeaderLines: 0,
            skipFooterLines: 0,
          },
          onProgress,
        )
        if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
          setCleanReport(res)
        }
        return `剥离完成：合法 ${res.cleanLines.toLocaleString()} 行，异常 ${res.badLines.toLocaleString()} 行`
      },
    )
  }

  async function runNormalize() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const out = await pickSavePath(deriveSiblingPath(requestPath, 'normalized'))
    if (!out) return
    if (
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== requestPath ||
      busyRef.current
    ) {
      return
    }
    setNormalizeReport(null)
    await runStreamTask(
      'norm',
      '正在流式去 BOM 并规范化换行符…',
      requestPath,
      requestVersion,
      async (taskId, onProgress) => {
        const res = await normalizeFile(
          taskId,
          requestPath,
          { outputPath: out, targetLineEnding: targetEol, stripUtf8Bom: stripBom },
          onProgress,
        )
        if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
          setNormalizeReport(res)
        }
        return `规范化写出完成：${res.outputPath}`
      },
      out,
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
        <section className="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div>
            <div className="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
              <div className="min-w-0">
                <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                  分离正常行与异常行
                </h2>
                <p className="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                  挑出乱码或错列行，分别保存为 .clean 与 .bad
                </p>
              </div>
              <UiButton
                variant="primary"
                size="sm"
                className="w-28 shrink-0 whitespace-nowrap"
                disabled={busy || !filePath}
                onClick={() => void runClean()}
              >
                <Eraser className="h-3.5 w-3.5" /> 开始分离
              </UiButton>
            </div>
            <p className="text-xs leading-relaxed text-[var(--muted-foreground)]">
              输出至同目录 <code>.clean</code> 与 <code>.bad</code>，不改动原文件。
            </p>
          </div>
          {cleanReport && (
            <div className="mt-3 flex flex-wrap gap-2 text-xs">
              <UiBadge tone="success">合法 {cleanReport.cleanLines.toLocaleString()} 行</UiBadge>
              <UiBadge tone={cleanReport.badLines > 0 ? 'destructive' : 'neutral'}>
                坏行 {cleanReport.badLines.toLocaleString()} 行
              </UiBadge>
            </div>
          )}
        </section>

        <section className="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div>
            <div className="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
              <div className="min-w-0">
                <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                  清理文件头并统一换行
                </h2>
                <p className="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                  去除隐藏的 UTF-8 BOM，统一输出 LF 或 CRLF
                </p>
              </div>
              <UiButton
                size="sm"
                className="w-28 shrink-0 whitespace-nowrap"
                disabled={busy || !filePath}
                onClick={() => void runNormalize()}
              >
                <FileSliders className="h-3.5 w-3.5" /> 执行转换
              </UiButton>
            </div>
            <div className="flex flex-wrap items-center gap-3 text-xs">
              <label className="inline-flex items-center gap-2">
                <span className="text-[var(--muted-foreground)]">目标换行</span>
                <select
                  value={targetEol}
                  onChange={(event) => setTargetEol(event.target.value as TargetLineEnding)}
                  className="ot-select"
                >
                  <option value="LF">LF (\n)</option>
                  <option value="CRLF">CRLF (\r\n)</option>
                </select>
              </label>
              <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
                <input
                  checked={stripBom}
                  onChange={(event) => setStripBom(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>去除 UTF-8 BOM</span>
              </label>
            </div>
          </div>
          {normalizeReport && (
            <div className="mt-3 font-mono text-[11px] text-[var(--success)]">
              已写出 {normalizeReport.totalLines.toLocaleString()} 行（
              {formatBytes(normalizeReport.bytesWritten)}）
            </div>
          )}
        </section>
      </div>

      <div className="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
        <section className="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div>
            <div className="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
              <div className="min-w-0">
                <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                  文件编码转换（转为 UTF-8）
                </h2>
                <p className="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                  将 GBK / GB18030 / UTF-16 等旧编码安全转为 UTF-8
                </p>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                <UiButton
                  size="sm"
                  variant="secondary"
                  disabled={!filePath}
                  onClick={() => void handleDetectEncoding()}
                >
                  探测编码
                </UiButton>
                <UiButton
                  size="sm"
                  className="w-24 shrink-0"
                  disabled={busy || !filePath}
                  onClick={() => void runTranscode()}
                >
                  <Languages className="h-3.5 w-3.5" /> 执行转码
                </UiButton>
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-3 text-xs">
              <label className="inline-flex items-center gap-2">
                <span className="text-[var(--muted-foreground)]">源编码</span>
                <select
                  value={sourceEncoding}
                  onChange={(event) => setSourceEncoding(event.target.value as SourceEncoding)}
                  className="ot-select"
                >
                  {ENCODING_OPTIONS.map(([val, label]) => (
                    <option key={val} value={val}>
                      {label}
                    </option>
                  ))}
                </select>
              </label>
              <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
                <input
                  checked={transcodeGenChk}
                  onChange={(event) => setTranscodeGenChk(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>生成 .chk</span>
              </label>
            </div>
          </div>
          {transcodeReport && (
            <div className="mt-3 font-mono text-[11px] text-[var(--success)]">
              {transcodeReport.detectedEncoding} → UTF-8（
              {formatBytes(transcodeReport.bytesWritten)}）
            </div>
          )}
        </section>

        <section className="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div>
            <div className="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
              <div className="min-w-0">
                <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                  .gz 压缩与解压
                </h2>
                <p className="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                  流式压缩或解压大体积 .gz 文件，支持同步生成 .chk
                </p>
              </div>
              <div className="flex shrink-0 gap-1.5">
                <UiButton
                  size="sm"
                  className="w-16 shrink-0 whitespace-nowrap"
                  disabled={busy || !filePath}
                  onClick={() => void runGzip(false)}
                >
                  <FileArchive className="h-3.5 w-3.5" /> 压缩
                </UiButton>
                <UiButton
                  size="sm"
                  className="w-16 shrink-0 whitespace-nowrap"
                  disabled={busy || !filePath}
                  onClick={() => void runGzip(true)}
                >
                  解压
                </UiButton>
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-3 text-xs">
              <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
                <input
                  checked={gzipGenChk}
                  onChange={(event) => setGzipGenChk(event.target.checked)}
                  type="checkbox"
                  className="accent-[var(--primary)]"
                />
                <span>输出后自动生成 .chk</span>
              </label>
            </div>
          </div>
          {gzipTransformReport && (
            <div className="mt-3 font-mono text-[11px] text-[var(--success)]">
              {formatBytes(gzipTransformReport.inputBytes)} →{' '}
              {formatBytes(gzipTransformReport.outputBytes)}
            </div>
          )}
        </section>
      </div>
    </div>
  )
}
