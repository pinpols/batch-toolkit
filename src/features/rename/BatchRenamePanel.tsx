import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { AlertTriangle, Check, Eye, FolderOpen, FolderPen, Play, Undo2 } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { useScopedVersion } from '@/hooks/useScopedVersion'
import { pickLocalDirectory } from '@/lib/ipc'
import {
  executeBatchRename,
  getLastRenameJournal,
  previewBatchRename,
  undoBatchRename,
} from '@/lib/ipcOps'
import type {
  BatchRenameOptions,
  BatchRenamePreviewReport,
  RenameCaseMode,
  RenameJournalEntry,
} from '@/types/ops'

const TEMPLATE_TOKENS = ['{name}', '{date}', '{seq:03}', '{ext}'] as const
const PREVIEW_DEBOUNCE_MS = 260

export interface BatchRenamePanelProps {
  droppedDir?: string
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** 批量重命名：规则配置、Dry-Run 冲突拦截预览、两阶段执行与一键撤销。 */
export function BatchRenamePanel({ droppedDir, onNotify }: BatchRenamePanelProps) {
  const [targetDir, setTargetDir] = useState('')
  const [extensionsText, setExtensionsText] = useState('')
  const [recursive, setRecursive] = useState(false)
  const [template, setTemplate] = useState('')
  const [find, setFind] = useState('')
  const [replace, setReplace] = useState('')
  const [useRegex, setUseRegex] = useState(false)
  const [prefix, setPrefix] = useState('')
  const [suffix, setSuffix] = useState('')
  const [caseMode, setCaseMode] = useState<RenameCaseMode>('KEEP')
  const [seqStart, setSeqStart] = useState(1)
  const [dateLabel, setDateLabel] = useState('')

  const [loading, setLoading] = useState(false)
  const [previewState, setPreviewState] = useState<{
    dir: string
    signature: string
    options: BatchRenameOptions
    report: BatchRenamePreviewReport
  } | null>(null)
  const [lastJournal, setLastJournal] = useState<RenameJournalEntry[]>([])

  const targetDirRef = useRef(targetDir)
  const notifyRef = useRef(onNotify)
  const previewSeqRef = useRef(0)
  const mountedRef = useRef(true)
  const journalLoadedRef = useRef(false)

  const options: BatchRenameOptions = {
    extensions: extensionsText
      .split(/[,，\s]+/)
      .map((part) => part.trim())
      .filter(Boolean),
    recursive,
    find,
    replace,
    useRegex,
    template,
    prefix,
    suffix,
    caseMode,
    seqStart: Math.max(0, seqStart),
    dateLabel: dateLabel.trim(),
  }
  const ruleSignature = JSON.stringify([
    extensionsText,
    recursive,
    template,
    find,
    replace,
    useRegex,
    prefix,
    suffix,
    caseMode,
    seqStart,
    dateLabel,
  ])
  const optionsRef = useRef(options)
  const ruleSignatureRef = useRef(ruleSignature)
  const previousRuleSignatureRef = useRef(ruleSignature)
  const { scopeVersion } = useScopedVersion(JSON.stringify([targetDir, ruleSignature]))
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    // 目录或任意规则变动后立即彻底清空旧预览，防止 A -> B -> A 往返复活未确认预览
    setPreviewState(null)
  }

  // 仅当预览严格匹配当前目录与规则快照时才生效；任一条件变动后立即失效，禁止执行未经预览的规则
  const preview =
    previewState && previewState.dir === targetDir && previewState.signature === ruleSignature
      ? previewState.report
      : null

  useLayoutEffect(() => {
    targetDirRef.current = targetDir
  }, [targetDir])

  useLayoutEffect(() => {
    notifyRef.current = onNotify
  }, [onNotify])

  useLayoutEffect(() => {
    if (ruleSignatureRef.current !== ruleSignature) {
      previewSeqRef.current += 1
    }
    optionsRef.current = options
    ruleSignatureRef.current = ruleSignature
  })

  const runPreview = useCallback(async (dirOverride?: string) => {
    const dir = dirOverride ?? targetDirRef.current
    if (!dir) return
    const seq = previewSeqRef.current + 1
    previewSeqRef.current = seq
    const requestSignature = ruleSignatureRef.current
    const requestOptions: BatchRenameOptions = {
      ...optionsRef.current,
      extensions: [...(optionsRef.current.extensions ?? [])],
    }
    setPreviewState(null)
    setLoading(true)
    try {
      const result = await previewBatchRename(dir, requestOptions)
      if (
        seq !== previewSeqRef.current ||
        targetDirRef.current !== dir ||
        ruleSignatureRef.current !== requestSignature
      ) {
        return
      }
      setPreviewState({
        dir,
        signature: requestSignature,
        options: requestOptions,
        report: result,
      })
    } catch (error) {
      if (seq === previewSeqRef.current) {
        setPreviewState(null)
        notifyRef.current('error', String(error))
      }
    } finally {
      if (seq === previewSeqRef.current) setLoading(false)
    }
  }, [])

  // 初始化时恢复上次批量重命名的撤销日志
  useEffect(() => {
    mountedRef.current = true
    if (!journalLoadedRef.current) {
      journalLoadedRef.current = true
      getLastRenameJournal()
        .then((saved) => {
          if (mountedRef.current && saved.length > 0) setLastJournal(saved)
        })
        .catch(() => {
          // 浏览器预览环境无 Tauri 后端时静默跳过
        })
    }
    return () => {
      mountedRef.current = false
    }
  }, [])

  // 拖入目录时立即切换目标目录并生成初次预览
  useEffect(() => {
    if (!droppedDir || droppedDir === targetDirRef.current) return
    targetDirRef.current = droppedDir
    setTargetDir(droppedDir)
    void runPreview(droppedDir)
  }, [droppedDir, runPreview])

  // 规则变化时防抖自动刷新 Dry-Run 预览
  useEffect(() => {
    if (previousRuleSignatureRef.current === ruleSignature) return
    previousRuleSignatureRef.current = ruleSignature
    if (!targetDirRef.current) return
    const timer = window.setTimeout(() => {
      void runPreview()
    }, PREVIEW_DEBOUNCE_MS)
    return () => window.clearTimeout(timer)
  }, [ruleSignature, runPreview])

  async function chooseDir() {
    try {
      const picked = await pickLocalDirectory()
      if (!picked) return
      targetDirRef.current = picked
      setTargetDir(picked)
      await runPreview(picked)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  async function runExecute() {
    const dir = targetDirRef.current
    if (
      !dir ||
      !previewState ||
      previewState.dir !== dir ||
      previewState.signature !== ruleSignatureRef.current ||
      previewState.report.changedFiles === 0 ||
      previewState.report.conflictCount > 0
    ) {
      return
    }
    const confirmedOptions = previewState.options
    setLoading(true)
    try {
      const result = await executeBatchRename(dir, confirmedOptions)
      setLastJournal(result.journal)
      onNotify(
        'info',
        `批量重命名完成：成功 ${result.renamedCount} 个，未变更跳过 ${result.skippedCount} 个（支持一键撤销）`,
      )
      await runPreview(dir)
    } catch (error) {
      onNotify('error', String(error))
    } finally {
      setLoading(false)
    }
  }

  async function runUndo() {
    if (lastJournal.length === 0) return
    setLoading(true)
    try {
      const result = await undoBatchRename(lastJournal)
      setLastJournal([])
      onNotify('info', `已安全回滚 ${result.renamedCount} 个文件名`)
      const dir = targetDirRef.current
      if (dir) await runPreview(dir)
    } catch (error) {
      onNotify('error', String(error))
    } finally {
      setLoading(false)
    }
  }

  function appendToken(token: string) {
    setTemplate((prev) => prev + token)
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="ot-card flex flex-wrap items-center justify-between gap-3 px-4 py-3">
        <div className="flex items-center gap-2.5">
          <span className="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-[var(--primary)]/14 text-[var(--primary)]">
            <FolderPen className="h-4 w-4" />
          </span>
          <div>
            <h2 className="text-[14px] font-semibold">批量重命名</h2>
            <p className="text-[11px] text-[var(--muted-foreground)]">
              实时预览变更与冲突拦截，支持一键撤销
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <UiButton
            variant={targetDir ? 'secondary' : 'primary'}
            size="sm"
            disabled={loading}
            onClick={() => void chooseDir()}
          >
            <FolderOpen className="h-3.5 w-3.5" />
            {targetDir ? '切换目录' : '选择目录'}
          </UiButton>
          {lastJournal.length > 0 && (
            <UiButton
              variant="secondary"
              size="sm"
              disabled={loading}
              onClick={() => void runUndo()}
            >
              <Undo2 className="h-3.5 w-3.5" />
              撤销上次（{lastJournal.length}）
            </UiButton>
          )}
        </div>
      </div>

      {/* 规则配置区 */}
      <section className="ot-card flex flex-col gap-3 p-4 text-[12px]">
        <div className="flex flex-wrap items-center justify-between gap-2">
          {targetDir ? (
            <span
              className="truncate font-mono text-[11px] text-[var(--muted-foreground)]"
              title={targetDir}
            >
              {targetDir}
            </span>
          ) : (
            <span className="text-[11px] text-[var(--muted-foreground)]">规则配置</span>
          )}
          <div className="flex items-center gap-3">
            <label className="flex items-center gap-1.5 text-[var(--muted-foreground)]">
              <span>扩展名过滤</span>
              <input
                value={extensionsText}
                onChange={(event) => setExtensionsText(event.target.value)}
                type="text"
                placeholder="如 csv,txt（留空=全部）"
                className="ot-input h-7 w-40 font-mono text-[11px]"
              />
            </label>
            <label className="flex items-center gap-1.5 text-[var(--muted-foreground)]">
              <input
                type="checkbox"
                checked={recursive}
                onChange={(event) => setRecursive(event.target.checked)}
                className="accent-[var(--primary)]"
              />
              <span>含子目录</span>
            </label>
          </div>
        </div>

        <div className="grid grid-cols-1 items-end gap-3 @2xl:grid-cols-3">
          <div className="flex flex-col gap-1 sm:col-span-2">
            <div className="flex min-h-6 items-center justify-between gap-2">
              <label htmlFor="rename-template-input" className="text-[var(--muted-foreground)]">
                整名模板（留空则走下方查找替换 / 前后缀）
              </label>
              <div className="flex items-center gap-1">
                {TEMPLATE_TOKENS.map((token) => (
                  <button
                    key={token}
                    type="button"
                    className="min-h-6 cursor-pointer rounded-md bg-[var(--muted)] px-2 py-0.5 font-mono text-[11px] text-[var(--foreground)] transition hover:bg-[var(--primary)]/15 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                    onClick={() => appendToken(token)}
                  >
                    {token}
                  </button>
                ))}
              </div>
            </div>
            <input
              id="rename-template-input"
              value={template}
              onChange={(event) => setTemplate(event.target.value)}
              type="text"
              placeholder="例如 PAY_{date}_{seq:03}"
              className="ot-input font-mono"
            />
          </div>

          <div className="grid grid-cols-2 items-end gap-2">
            <label className="flex flex-col gap-1">
              <span className="flex min-h-6 items-center text-[var(--muted-foreground)]">
                起始序号
              </span>
              <input
                type="number"
                min="0"
                value={seqStart}
                onChange={(event) => setSeqStart(Number(event.target.value) || 0)}
                className="ot-input font-mono tabular"
              />
            </label>
            <label className="flex flex-col gap-1">
              <span className="flex min-h-6 items-center text-[var(--muted-foreground)]">
                大小写
              </span>
              <select
                value={caseMode}
                onChange={(event) => setCaseMode(event.target.value as RenameCaseMode)}
                className="ot-select"
              >
                <option value="KEEP">保持原样</option>
                <option value="LOWER">全小写</option>
                <option value="UPPER">全大写</option>
              </select>
            </label>
          </div>

          <label className="flex flex-col gap-1">
            <span className="text-[var(--muted-foreground)]">查找文本 / 正则</span>
            <input
              value={find}
              onChange={(event) => setFind(event.target.value)}
              type="text"
              placeholder="待替换片段"
              className="ot-input font-mono"
            />
          </label>
          <label className="flex flex-col gap-1">
            <span className="text-[var(--muted-foreground)]">替换为</span>
            <input
              value={replace}
              onChange={(event) => setReplace(event.target.value)}
              type="text"
              placeholder="新片段"
              className="ot-input font-mono"
            />
          </label>
          <div className="grid grid-cols-2 gap-2">
            <label className="flex flex-col gap-1">
              <span className="text-[var(--muted-foreground)]">前缀</span>
              <input
                value={prefix}
                onChange={(event) => setPrefix(event.target.value)}
                type="text"
                className="ot-input font-mono"
              />
            </label>
            <label className="flex flex-col gap-1">
              <span className="text-[var(--muted-foreground)]">后缀</span>
              <input
                value={suffix}
                onChange={(event) => setSuffix(event.target.value)}
                type="text"
                className="ot-input font-mono"
              />
            </label>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div className="flex items-center gap-4">
            <label className="flex items-center gap-1.5 text-[var(--muted-foreground)]">
              <input
                type="checkbox"
                checked={useRegex}
                onChange={(event) => setUseRegex(event.target.checked)}
                className="accent-[var(--primary)]"
              />
              <span>启用正则替换</span>
            </label>
            <label className="flex items-center gap-1.5 text-[var(--muted-foreground)]">
              <span>自定义 {'{date}'}</span>
              <input
                value={dateLabel}
                onChange={(event) => setDateLabel(event.target.value)}
                type="text"
                placeholder="默认今日 YYYYMMDD"
                className="ot-input h-7 w-36 font-mono text-[11px]"
              />
            </label>
          </div>

          <div className="flex items-center gap-2">
            <UiButton
              variant="secondary"
              size="sm"
              disabled={!targetDir || loading}
              onClick={() => void runPreview()}
            >
              <Eye className="h-3.5 w-3.5" />
              生成预览（Dry-Run）
            </UiButton>
            <UiButton
              variant="primary"
              size="sm"
              disabled={
                !targetDir ||
                loading ||
                !preview ||
                preview.changedFiles === 0 ||
                preview.conflictCount > 0
              }
              onClick={() => void runExecute()}
            >
              <Play className="h-3.5 w-3.5" />
              执行重命名（{preview?.changedFiles ?? 0}）
            </UiButton>
          </div>
        </div>
      </section>

      {/* 未选择目录时的精简空态（目录选择统一收敛在顶部） */}
      {!targetDir && (
        <section className="ot-card flex flex-col items-center justify-center gap-1.5 px-6 py-10 text-center">
          <span className="inline-flex h-10 w-10 items-center justify-center rounded-xl bg-[var(--muted)] text-[var(--muted-foreground)]">
            <FolderOpen className="h-5 w-5" />
          </span>
          <div className="mt-1 text-[13px] font-medium text-[var(--foreground)]">尚未选择目录</div>
          <p className="max-w-sm text-[12px] text-[var(--muted-foreground)]">
            在右上角选择目录后，将自动生成重命名预览
          </p>
        </section>
      )}

      {/* 预览结果表 */}
      {preview && (
        <section className="ot-card flex flex-col gap-2.5 p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-[12px]">
              <span className="font-semibold">重命名预览</span>
              <UiBadge tone="neutral">共 {preview.totalFiles} 个文件</UiBadge>
              <UiBadge tone="primary">将变更 {preview.changedFiles} 个</UiBadge>
              {preview.conflictCount > 0 && (
                <UiBadge tone="destructive">冲突 {preview.conflictCount} 个（已禁止执行）</UiBadge>
              )}
            </div>
          </div>

          <div className="max-h-80 overflow-auto rounded-lg border border-[var(--border)]">
            <table className="w-full border-collapse text-left text-[12px]">
              <thead className="sticky top-0 bg-[var(--muted)] text-[11px] text-[var(--muted-foreground)]">
                <tr>
                  <th className="px-3 py-1.5 font-medium">原文件名</th>
                  <th className="px-3 py-1.5 font-medium">目标文件名</th>
                  <th className="w-36 px-3 py-1.5 font-medium">状态</th>
                </tr>
              </thead>
              <tbody>
                {preview.items.map((item) => (
                  <tr
                    key={item.oldPath}
                    className={`border-t border-[var(--border)]/60 ${
                      item.conflict ? 'bg-[var(--destructive)]/8' : ''
                    }`}
                  >
                    <td className="px-3 py-1.5 font-mono text-[var(--muted-foreground)]">
                      {item.oldName}
                    </td>
                    <td
                      className={`px-3 py-1.5 font-mono ${
                        item.changed
                          ? 'font-medium text-[var(--foreground)]'
                          : 'text-[var(--muted-foreground)]'
                      }`}
                    >
                      {item.newName}
                    </td>
                    <td className="px-3 py-1.5 text-[11px]">
                      {item.conflict ? (
                        <span className="inline-flex items-center gap-1 text-[var(--destructive)]">
                          <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                          {item.conflict}
                        </span>
                      ) : item.changed ? (
                        <span className="inline-flex items-center gap-1 text-[var(--success)]">
                          <Check className="h-3.5 w-3.5 shrink-0" />
                          待重命名
                        </span>
                      ) : (
                        <span className="text-[var(--muted-foreground)]">未变化</span>
                      )}
                    </td>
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
