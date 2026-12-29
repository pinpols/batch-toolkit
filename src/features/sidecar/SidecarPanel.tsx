import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Download, FileCheck2, FolderSearch, ShieldCheck } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { formatBytes } from '@/lib/format'
import {
  createTaskId,
  generateChk,
  pickLocalDirectory,
  pickSavePath,
  verifyChk,
  verifyDirectoryChk,
  writeTextFile,
} from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type {
  ChkManifest,
  ChkVerifyResult,
  DirectoryChkVerifyReport,
  TaskProgress,
} from '@/types/toolkit'

type SidecarSchemaVersion = 'file-sidecar-manifest-v1' | 'dispatch-sidecar-manifest-v1'

export interface SidecarPanelProps {
  filePath: string
  fileVersion?: number
  busy: boolean
  droppedDir?: string
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

function arrivalStatusLabel(status: string): string {
  if (status === 'VERIFIED') return '校验通过'
  if (status === 'MISSING_CHK') return '缺少 .chk'
  return '完整性失败'
}

function arrivalStatusTone(status: string): 'success' | 'warning' | 'destructive' {
  if (status === 'VERIFIED') return 'success'
  if (status === 'MISSING_CHK') return 'warning'
  return 'destructive'
}

/** 清单验签面板：生成合规 .chk、核验单文件及目录到达组完整性并导出摘要。 */
export function SidecarPanel({
  filePath,
  fileVersion = 0,
  busy,
  droppedDir,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: SidecarPanelProps) {
  const [schemaVersion, setSchemaVersion] = useState<SidecarSchemaVersion>(
    'file-sidecar-manifest-v1',
  )
  const [bizDate, setBizDate] = useState('')
  const [batchNo, setBatchNo] = useState('')
  const [fileGroupCode, setFileGroupCode] = useState('')
  const [tenantId, setTenantId] = useState('')
  const [generatedManifest, setGeneratedManifest] = useState<ChkManifest | null>(null)
  const [verifyResult, setVerifyResult] = useState<ChkVerifyResult | null>(null)
  const [dirReport, setDirReport] = useState<DirectoryChkVerifyReport | null>(null)
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    // 切换、重开或清空文件时立即清空单文件 .chk 生成与验签结果，防止 A -> B -> A 往返复活旧状态
    setGeneratedManifest(null)
    setVerifyResult(null)
  }
  const lastAutoDirRef = useRef('')
  const generateSeqRef = useRef(0)
  const verifySeqRef = useRef(0)
  const dirSeqRef = useRef(0)
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)
  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
  }, [busy, filePath])

  const runVerifyDirectory = useCallback(
    (overrideDir?: string) => {
      if (busyRef.current) return
      const dirPromise = overrideDir ? Promise.resolve(overrideDir) : pickLocalDirectory()
      dirPromise
        .then((dir) => {
          if (!dir || busyRef.current) return
          const seq = dirSeqRef.current + 1
          dirSeqRef.current = seq
          setDirReport(null)
          const taskId = createTaskId('chk-dir')
          onTaskStart(taskId, '正在批量核验目录到达组 .chk…', dir)
          let outcome: TaskOutcome = { status: 'error', summary: '目录核验未完成' }
          verifyDirectoryChk(taskId, dir)
            .then((report) => {
              if (report.totalFiles === 0) {
                const summary = '目录内未找到待核验的数据文件'
                outcome = { status: 'success', summary }
                if (seq === dirSeqRef.current) {
                  setDirReport(report)
                  onNotify('info', summary)
                }
              } else {
                const summary = `目录核验完成：共 ${report.totalFiles} 个文件，通过 ${report.verifiedCount}，缺失 .chk ${report.missingChkCount}，失败 ${report.failedCount}`
                outcome = { status: report.allVerified ? 'success' : 'error', summary }
                if (seq === dirSeqRef.current) {
                  setDirReport(report)
                  onNotify(report.allVerified ? 'info' : 'error', summary)
                }
              }
            })
            .catch((error: unknown) => {
              outcome = taskOutcomeFromError(error)
              if (seq === dirSeqRef.current) onNotify('error', String(error))
            })
            .finally(() => {
              onTaskEnd(taskId, outcome)
            })
        })
        .catch((error: unknown) => {
          onNotify('error', String(error))
        })
    },
    [onNotify, onTaskEnd, onTaskStart],
  )

  useEffect(() => {
    if (!droppedDir) return
    if (lastAutoDirRef.current === droppedDir) return
    if (busy) return
    lastAutoDirRef.current = droppedDir
    runVerifyDirectory(droppedDir)
  }, [busy, droppedDir, runVerifyDirectory])

  async function runGenerate() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const seq = generateSeqRef.current + 1
    generateSeqRef.current = seq
    const targetSchema = schemaVersion
    setGeneratedManifest(null)
    const taskId = createTaskId('chk-gen')
    onTaskStart(taskId, '正在流式计算 SHA-256 并生成 .chk…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '生成 .chk 未完成' }
    try {
      const [chkPath, manifest] = await generateChk(
        taskId,
        requestPath,
        {
          schemaVersion: targetSchema,
          bizDate: bizDate.trim() || null,
          batchNo: batchNo.trim() || null,
          fileGroupCode: fileGroupCode.trim() || null,
          tenantId: tenantId.trim() || null,
        },
        (progress) => onTaskProgress(taskId, progress),
      )
      const summary = `已生成合规 ${targetSchema}：${chkPath}`
      outcome = { status: 'success', summary, outputPath: chkPath }
      if (
        isVersionCurrent(requestVersion) &&
        seq === generateSeqRef.current &&
        filePathRef.current === requestPath
      ) {
        setGeneratedManifest(manifest)
        onNotify('info', summary)
      }
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (
        isVersionCurrent(requestVersion) &&
        seq === generateSeqRef.current &&
        filePathRef.current === requestPath
      ) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runVerify() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const seq = verifySeqRef.current + 1
    verifySeqRef.current = seq
    setVerifyResult(null)
    const taskId = createTaskId('chk-verify')
    onTaskStart(taskId, '正在流式核验数据文件与 .chk…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '验签未完成' }
    try {
      const result = await verifyChk(taskId, requestPath, null, (progress) =>
        onTaskProgress(taskId, progress),
      )
      const summary = result.valid
        ? '验签通过：SHA-256、字节数、文件名与记录数全部一致'
        : `验签失败：${result.mismatches.join('；')}`
      outcome = { status: result.valid ? 'success' : 'error', summary }
      if (
        isVersionCurrent(requestVersion) &&
        seq === verifySeqRef.current &&
        filePathRef.current === requestPath
      ) {
        setVerifyResult(result)
        onNotify(result.valid ? 'info' : 'error', summary)
      }
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (
        isVersionCurrent(requestVersion) &&
        seq === verifySeqRef.current &&
        filePathRef.current === requestPath
      ) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function exportArrivalSummary() {
    if (!dirReport) return
    const snapshot = dirReport
    const snapshotSeq = dirSeqRef.current
    const target = await pickSavePath('arrival-group-summary.json')
    if (!target || dirSeqRef.current !== snapshotSeq) return
    try {
      await writeTextFile(
        target,
        JSON.stringify(
          {
            exportedAt: new Date().toISOString(),
            summaryVersion: 'arrival-group-summary-v1',
            ...snapshot,
          },
          null,
          2,
        ),
      )
      onNotify('info', `到达组核验清单已导出至：${target}`)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <div className="flex items-center gap-2">
              <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                .chk 校验清单生成与核验
              </h2>
              <select
                value={schemaVersion}
                onChange={(event) => setSchemaVersion(event.target.value as SidecarSchemaVersion)}
                className="ot-select h-6 pl-2 pr-7 text-[11px]"
                aria-label="清单协议版本"
              >
                <option value="file-sidecar-manifest-v1">接收校验 (v1)</option>
                <option value="dispatch-sidecar-manifest-v1">发送回盘 (v1)</option>
              </select>
            </div>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              生成或核对配套 .chk 校验文件，统一使用 SHA-256 指纹，自动拦截不安全配置
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <UiButton
              variant="primary"
              size="sm"
              className="w-24 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath}
              title={!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined}
              onClick={() => void runGenerate()}
            >
              <FileCheck2 className="h-3.5 w-3.5" /> 生成 .chk
            </UiButton>
            <UiButton
              size="sm"
              className="w-24 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath}
              title={!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined}
              onClick={() => void runVerify()}
            >
              <ShieldCheck className="h-3.5 w-3.5" /> 核验 .chk
            </UiButton>
            <UiButton
              size="sm"
              className="w-24 shrink-0 whitespace-nowrap"
              disabled={busy}
              onClick={() => runVerifyDirectory()}
            >
              <FolderSearch className="h-3.5 w-3.5" /> 核验目录
            </UiButton>
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>业务日期</span>
            <input
              value={bizDate}
              onChange={(event) => setBizDate(event.target.value)}
              className="ot-input"
              placeholder="YYYY-MM-DD"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>批次号</span>
            <input
              value={batchNo}
              onChange={(event) => setBatchNo(event.target.value)}
              className="ot-input"
              placeholder="选填"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>文件分组</span>
            <input
              value={fileGroupCode}
              onChange={(event) => setFileGroupCode(event.target.value)}
              className="ot-input"
              placeholder="选填"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>租户编号</span>
            <input
              value={tenantId}
              onChange={(event) => setTenantId(event.target.value)}
              className="ot-input"
              placeholder="选填"
            />
          </label>
        </div>
      </section>

      {verifyResult && (
        <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div className="mb-2 flex items-center gap-2">
            <UiBadge tone={verifyResult.valid ? 'success' : 'destructive'}>
              {verifyResult.valid ? '校验通过' : '校验不通过'}
            </UiBadge>
            <span className="truncate font-mono text-xs text-[var(--muted-foreground)]">
              {verifyResult.chkPath}
            </span>
          </div>
          <div className="grid grid-cols-1 gap-3 text-xs @2xl:grid-cols-2">
            <div className="ot-tile font-mono">
              <div className="mb-1 text-[11px] text-[var(--muted-foreground)]">清单记录值</div>
              <div>文件大小: {verifyResult.expected.sizeBytes.toLocaleString()} B</div>
              <div className="break-all">SHA-256: {verifyResult.expected.checksumValue}</div>
              {verifyResult.expected.recordCount != null && (
                <div>记录行数: {verifyResult.expected.recordCount.toLocaleString()}</div>
              )}
            </div>
            <div className="ot-tile font-mono">
              <div className="mb-1 text-[11px] text-[var(--muted-foreground)]">文件实际值</div>
              <div
                className={
                  verifyResult.expected.sizeBytes !== verifyResult.actual.sizeBytes
                    ? 'font-semibold text-[var(--destructive)]'
                    : ''
                }
              >
                文件大小: {verifyResult.actual.sizeBytes.toLocaleString()} B
              </div>
              <div
                className={`break-all ${
                  verifyResult.expected.checksumValue.toLowerCase() !==
                  verifyResult.actual.checksumValue.toLowerCase()
                    ? 'font-semibold text-[var(--destructive)]'
                    : ''
                }`}
              >
                SHA-256: {verifyResult.actual.checksumValue}
              </div>
              {verifyResult.actual.recordCount != null && (
                <div
                  className={
                    verifyResult.expected.recordCount != null &&
                    verifyResult.expected.recordCount !== verifyResult.actual.recordCount
                      ? 'font-semibold text-[var(--destructive)]'
                      : ''
                  }
                >
                  记录行数: {verifyResult.actual.recordCount.toLocaleString()}
                </div>
              )}
            </div>
          </div>
        </section>
      )}

      {generatedManifest && (
        <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div className="mb-2 text-xs font-semibold text-[var(--foreground)]">
            已生成的 .chk 清单内容
          </div>
          <pre className="max-h-56 overflow-auto rounded-lg bg-[var(--muted)] p-3 font-mono text-xs leading-relaxed">
            {JSON.stringify(generatedManifest, null, 2)}
          </pre>
        </section>
      )}

      {dirReport && (
        <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <UiBadge
                tone={
                  dirReport.totalFiles === 0
                    ? 'neutral'
                    : dirReport.allVerified
                      ? 'success'
                      : 'warning'
                }
              >
                {dirReport.totalFiles === 0
                  ? '目录为空'
                  : dirReport.allVerified
                    ? '全部校验通过'
                    : '存在缺失或异常文件'}
              </UiBadge>
              <span className="font-mono text-xs text-[var(--muted-foreground)]">
                {dirReport.directory}
              </span>
            </div>
            <div className="flex items-center gap-2">
              <span className="font-mono text-xs tabular text-[var(--muted-foreground)]">
                通过 {dirReport.verifiedCount} / 缺 .chk {dirReport.missingChkCount} / 失败{' '}
                {dirReport.failedCount}
              </span>
              <UiButton size="sm" variant="ghost" onClick={() => void exportArrivalSummary()}>
                <Download className="h-3.5 w-3.5" /> 导出清单摘要
              </UiButton>
            </div>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-[var(--border)] text-[var(--muted-foreground)]">
                  <th className="py-2 pr-3 font-medium">文件名</th>
                  <th className="py-2 pr-3 font-medium">大小</th>
                  <th className="py-2 pr-3 font-medium">状态</th>
                  <th className="py-2 font-medium">说明</th>
                </tr>
              </thead>
              <tbody>
                {dirReport.items.map((item) => (
                  <tr key={item.filePath} className="border-b border-[var(--border)]/60">
                    <td className="py-1.5 pr-3 font-mono">{item.fileName}</td>
                    <td className="py-1.5 pr-3 font-mono tabular">
                      {item.sizeBytes != null ? formatBytes(item.sizeBytes) : '-'}
                    </td>
                    <td className="py-1.5 pr-3">
                      <UiBadge tone={arrivalStatusTone(item.status)} title={item.status}>
                        {arrivalStatusLabel(item.status)}
                      </UiBadge>
                    </td>
                    <td className="py-1.5">{item.detail}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}
    </div>
  )
}
