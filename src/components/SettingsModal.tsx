import { useEffect, useRef, useState } from 'react'
import {
  Check,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  Globe,
  HelpCircle,
  Monitor,
  Moon,
  RefreshCw,
  Settings,
  Sun,
  Terminal,
  Trash2,
  X,
} from 'lucide-react'

import { McpSetupSection } from '@/components/McpSetupSection'
import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { UiTabs } from '@/components/ui/UiTabs'
import { useTheme, type ThemeMode } from '@/hooks/useTheme'
import { getCliInstallStatus, installCli, revealInFolder, uninstallCli } from '@/lib/ipc'
import { checkAppUpdate, cleanupLocalData, getDiagnosticSummary } from '@/lib/ipcOps'
import type { AppUpdateCheckResult, DiagnosticSummary, LocalDataCleanupReport } from '@/types/ops'
import type { CliInstallStatus } from '@/types/toolkit'

export interface SettingsModalProps {
  open: boolean
  onClose: () => void
  onOpenTips: () => void
}

type SettingsTab = 'general' | 'mcp'

const settingsTabs: readonly { id: SettingsTab; label: string }[] = [
  { id: 'general', label: '常规设置' },
  { id: 'mcp', label: 'AI 接入 (MCP)' },
]

const themeOptions: Array<{ id: ThemeMode; label: string; icon: typeof Sun }> = [
  { id: 'light', label: '明亮', icon: Sun },
  { id: 'dark', label: '暗黑', icon: Moon },
  { id: 'system', label: '跟随系统', icon: Monitor },
]

function SettingsDialog({ onClose, onOpenTips }: Omit<SettingsModalProps, 'open'>) {
  const { mode: themeMode, setThemeMode } = useTheme()
  const [activeTab, setActiveTab] = useState<SettingsTab>('general')
  const [mcpResetKey, setMcpResetKey] = useState(0)

  const [cliStatus, setCliStatus] = useState<CliInstallStatus | null>(null)
  const [cliBusy, setCliBusy] = useState(false)
  const [cliFeedback, setCliFeedback] = useState<{ kind: 'info' | 'error'; text: string } | null>(
    null,
  )
  const [updateBusy, setUpdateBusy] = useState(false)
  const [updateResult, setUpdateResult] = useState<AppUpdateCheckResult | null>(null)
  const [updateError, setUpdateError] = useState<string | null>(null)
  const [diagSummary, setDiagSummary] = useState<DiagnosticSummary | null>(null)
  const [diagCopied, setDiagCopied] = useState(false)
  const [cleanupConfirmOpen, setCleanupConfirmOpen] = useState(false)
  const [cleanupAlsoCli, setCleanupAlsoCli] = useState(true)
  const [cleanupBusy, setCleanupBusy] = useState(false)
  const [cleanupResult, setCleanupResult] = useState<LocalDataCleanupReport | null>(null)
  const [cleanupError, setCleanupError] = useState<string | null>(null)
  const diagTimerRef = useRef<number | null>(null)

  useEffect(() => {
    let alive = true
    void getCliInstallStatus()
      .then((status) => {
        if (alive) setCliStatus(status)
      })
      .catch(() => {
        if (alive) setCliStatus(null)
      })
    return () => {
      alive = false
    }
  }, [])

  useEffect(
    () => () => {
      if (diagTimerRef.current !== null) window.clearTimeout(diagTimerRef.current)
    },
    [],
  )

  async function refreshCliStatus() {
    try {
      setCliStatus(await getCliInstallStatus())
    } catch {
      setCliStatus(null)
    }
  }

  async function handleInstallCli() {
    if (cliBusy) return
    setCliBusy(true)
    setCliFeedback(null)
    try {
      const res = await installCli()
      setCliFeedback({ kind: 'info', text: res.message })
      await refreshCliStatus()
    } catch (e) {
      setCliFeedback({ kind: 'error', text: String(e) })
    } finally {
      setCliBusy(false)
    }
  }

  async function handleUninstallCli() {
    if (cliBusy) return
    setCliBusy(true)
    setCliFeedback(null)
    try {
      const res = await uninstallCli()
      setCliFeedback({ kind: 'info', text: res.message })
      await refreshCliStatus()
    } catch (e) {
      setCliFeedback({ kind: 'error', text: String(e) })
    } finally {
      setCliBusy(false)
    }
  }

  async function handleCheckUpdate() {
    setUpdateBusy(true)
    setUpdateError(null)
    try {
      setUpdateResult(await checkAppUpdate())
    } catch (e) {
      setUpdateError(String(e))
    } finally {
      setUpdateBusy(false)
    }
  }

  async function handleCopyDiag() {
    try {
      const summary = diagSummary ?? (await getDiagnosticSummary())
      setDiagSummary(summary)
      await navigator.clipboard.writeText(summary.summaryText)
      setDiagCopied(true)
      if (diagTimerRef.current !== null) window.clearTimeout(diagTimerRef.current)
      diagTimerRef.current = window.setTimeout(() => {
        setDiagCopied(false)
        diagTimerRef.current = null
      }, 1800)
    } catch {
      // 剪贴板不可用时静默
    }
  }

  async function handleOpenLogDir() {
    try {
      const summary = diagSummary ?? (await getDiagnosticSummary())
      setDiagSummary(summary)
      await revealInFolder(summary.logDir)
    } catch {
      // 非桌面端忽略
    }
  }

  async function handleConfirmCleanup() {
    if (cleanupBusy) return
    setCleanupBusy(true)
    setCleanupError(null)
    setCleanupResult(null)
    try {
      const report = await cleanupLocalData(cleanupAlsoCli)
      // 同步清理前端本地偏好（主题、最近文件、快捷键提示等），不触碰任何业务数据文件
      try {
        window.localStorage.clear()
      } catch {
        // 忽略受限存储环境
      }
      setCleanupResult(report)
      setCleanupConfirmOpen(false)
      setDiagSummary(null)
      setMcpResetKey((prev) => prev + 1)
      await refreshCliStatus()
    } catch (e) {
      setCleanupError(String(e))
    } finally {
      setCleanupBusy(false)
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4 backdrop-blur-[2px]"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div className="flex max-h-[85vh] w-full max-w-xl flex-col overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--card)] shadow-2xl">
        <div className="flex items-center justify-between border-b border-[var(--border)]/70 px-4 py-3">
          <div className="flex items-center gap-2 text-[13px] font-semibold text-[var(--foreground)]">
            <Settings className="h-4 w-4 text-[var(--primary)]" />
            <span>设置</span>
          </div>
          <button
            type="button"
            className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            aria-label="关闭设置"
            onClick={onClose}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="border-b border-[var(--border)]/60 px-4 py-2">
          <UiTabs
            value={activeTab}
            items={settingsTabs}
            onChange={setActiveTab}
            ariaLabel="设置分组"
          />
        </div>

        <div className="flex flex-col gap-3.5 overflow-y-auto p-4">
          {activeTab === 'mcp' ? (
            <McpSetupSection
              key={mcpResetKey}
              cliStatus={cliStatus}
              cliBusy={cliBusy}
              onInstallCli={() => void handleInstallCli()}
            />
          ) : (
            <>
              {/* 1. 外观主题 */}
              <div className="ot-tile flex items-center justify-between gap-3">
                <div className="text-xs font-medium text-[var(--foreground)]">外观主题</div>
                <div className="inline-flex items-center gap-1 rounded-lg bg-[var(--muted)] p-0.5 text-xs">
                  {themeOptions.map((opt) => {
                    const Icon = opt.icon
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        className={`inline-flex min-h-7 cursor-pointer items-center gap-1 rounded-md px-2.5 py-1 transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                          themeMode === opt.id
                            ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-xs'
                            : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
                        }`}
                        onClick={() => setThemeMode(opt.id)}
                      >
                        <Icon className="h-3.5 w-3.5" />
                        {opt.label}
                      </button>
                    )
                  })}
                </div>
              </div>

              {/* 1.5 界面语言（预留多语言切换入口）与快捷键速查 */}
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div className="ot-tile flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 text-xs font-medium text-[var(--foreground)]">
                    <Globe className="h-3.5 w-3.5 text-[var(--muted-foreground)]" />
                    <span>界面语言</span>
                  </div>
                  <select className="ot-select h-7 w-28" aria-label="界面语言" defaultValue="zh-CN">
                    <option value="zh-CN">简体中文</option>
                    <option value="en-US" disabled>
                      English (敬请期待)
                    </option>
                  </select>
                </div>

                <div className="ot-tile flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 text-xs font-medium text-[var(--foreground)]">
                    <HelpCircle className="h-3.5 w-3.5 text-[var(--muted-foreground)]" />
                    <span>快捷键与命令</span>
                  </div>
                  <UiButton size="sm" onClick={onOpenTips}>
                    查看
                  </UiButton>
                </div>
              </div>

              {/* 2. 命令行工具 ottok 可选安装 */}
              <div className="ot-tile flex flex-col gap-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 text-xs font-medium text-[var(--foreground)]">
                    <Terminal className="h-3.5 w-3.5 text-[var(--primary)]" />
                    <span>
                      命令行工具 <code className="font-mono">ottok</code>
                    </span>
                    {cliStatus?.installed ? (
                      <UiBadge tone="success">已安装</UiBadge>
                    ) : cliStatus ? (
                      <UiBadge tone="neutral">未安装</UiBadge>
                    ) : null}
                  </div>
                  {cliStatus && (
                    <div className="flex items-center gap-1.5">
                      {!cliStatus.installed ? (
                        <UiButton
                          variant="primary"
                          size="sm"
                          disabled={cliBusy || !cliStatus.sourceFound}
                          onClick={() => void handleInstallCli()}
                        >
                          <Download className="h-3.5 w-3.5" /> 安装命令行
                        </UiButton>
                      ) : (
                        <UiButton
                          variant="secondary"
                          size="sm"
                          disabled={cliBusy}
                          onClick={() => void handleUninstallCli()}
                        >
                          <Trash2 className="h-3.5 w-3.5" /> 卸载命令行
                        </UiButton>
                      )}
                    </div>
                  )}
                </div>
                <p className="text-[11px] text-[var(--muted-foreground)]">
                  {cliStatus ? (
                    <>
                      安装至{' '}
                      <code className="font-mono text-[var(--foreground)]">
                        {cliStatus.targetDir}
                      </code>
                      {cliStatus.platform === 'windows' && '（D 盘不可用时回退 C 盘）'}
                    </>
                  ) : (
                    '可一键安装至当前用户 PATH，无需手动配置环境变量。'
                  )}
                </p>
                {cliFeedback && (
                  <div
                    className={`rounded-md px-2.5 py-1.5 text-[11px] ${
                      cliFeedback.kind === 'error'
                        ? 'bg-[var(--destructive)]/12 text-[var(--destructive)]'
                        : 'bg-[var(--success)]/12 text-[var(--success)]'
                    }`}
                  >
                    {cliFeedback.text}
                  </div>
                )}
              </div>

              {/* 3. 更新与日志 */}
              <div className="ot-tile flex flex-col gap-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-xs font-medium text-[var(--foreground)]">更新与日志</span>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <UiButton
                      variant="secondary"
                      size="sm"
                      disabled={updateBusy}
                      onClick={() => void handleCheckUpdate()}
                    >
                      <RefreshCw
                        className={`h-3.5 w-3.5 motion-reduce:animate-none ${updateBusy ? 'animate-spin' : ''}`}
                      />
                      检查更新
                    </UiButton>
                    <UiButton variant="secondary" size="sm" onClick={() => void handleOpenLogDir()}>
                      <FolderOpen className="h-3.5 w-3.5" /> 打开日志目录
                    </UiButton>
                    <UiButton variant="secondary" size="sm" onClick={() => void handleCopyDiag()}>
                      {diagCopied ? (
                        <Check className="h-3.5 w-3.5 text-[var(--success)]" />
                      ) : (
                        <Copy className="h-3.5 w-3.5" />
                      )}
                      {diagCopied ? '已复制摘要' : '复制诊断摘要'}
                    </UiButton>
                  </div>
                </div>
                <p className="text-[11px] text-[var(--muted-foreground)]">
                  日志本地轮转且不含业务数据 · 仅手动触发更新检查
                </p>
                {updateResult && (
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-md bg-[var(--muted)]/70 px-2.5 py-1.5 text-[11px]">
                    <span>
                      {updateResult.hasUpdate ? (
                        <>
                          发现新版本{' '}
                          <strong className="font-mono">v{updateResult.latestVersion}</strong>（当前
                          v{updateResult.currentVersion}）
                        </>
                      ) : (
                        <>
                          当前已是最新版本（
                          <span className="font-mono">v{updateResult.currentVersion}</span>）
                        </>
                      )}
                    </span>
                    {updateResult.hasUpdate && (
                      <a
                        href={updateResult.releaseUrl}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="inline-flex items-center gap-1 font-medium text-[var(--primary)] hover:underline"
                      >
                        前往下载 <ExternalLink className="h-3 w-3" />
                      </a>
                    )}
                  </div>
                )}
                {updateError && (
                  <div className="rounded-md bg-[var(--destructive)]/10 px-2.5 py-1.5 text-[11px] text-[var(--destructive)]">
                    {updateError}
                  </div>
                )}
              </div>

              {/* 4. 清理本地数据 */}
              <div className="ot-tile flex flex-col gap-2 border-[var(--destructive)]/25">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-xs font-medium text-[var(--foreground)]">清理本地数据</span>
                  {!cleanupConfirmOpen && (
                    <UiButton
                      variant="destructive"
                      size="sm"
                      disabled={cleanupBusy}
                      onClick={() => setCleanupConfirmOpen(true)}
                    >
                      <Trash2 className="h-3.5 w-3.5" /> 清理数据
                    </UiButton>
                  )}
                </div>
                <p className="text-[11px] text-[var(--muted-foreground)]">
                  清空日志、任务历史与偏好设置，不影响任何业务文件。
                </p>
                <label className="inline-flex h-7 cursor-pointer items-center gap-1.5 text-[11px] text-[var(--muted-foreground)]">
                  <input
                    type="checkbox"
                    className="accent-[var(--primary)]"
                    checked={cleanupAlsoCli}
                    onChange={(event) => setCleanupAlsoCli(event.target.checked)}
                  />
                  <span>同时卸载 ottok 命令行及 PATH 配置</span>
                </label>

                {cleanupConfirmOpen && (
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-[var(--destructive)]/35 bg-[var(--destructive)]/8 px-2.5 py-2 text-[11px]">
                    <span className="text-[var(--foreground)]">
                      确认清空本机 OttoK 配置与日志？此操作不可撤销。
                    </span>
                    <div className="flex items-center gap-1.5">
                      <UiButton
                        variant="ghost"
                        size="sm"
                        disabled={cleanupBusy}
                        onClick={() => setCleanupConfirmOpen(false)}
                      >
                        取消
                      </UiButton>
                      <UiButton
                        variant="destructive"
                        size="sm"
                        disabled={cleanupBusy}
                        onClick={() => void handleConfirmCleanup()}
                      >
                        <Trash2 className="h-3.5 w-3.5" /> {cleanupBusy ? '清理中…' : '确认清理'}
                      </UiButton>
                    </div>
                  </div>
                )}

                {cleanupResult && (
                  <div className="rounded-md bg-[var(--success)]/12 px-2.5 py-1.5 text-[11px] text-[var(--success)]">
                    {cleanupResult.message}
                  </div>
                )}
                {cleanupError && (
                  <div className="rounded-md bg-[var(--destructive)]/10 px-2.5 py-1.5 text-[11px] text-[var(--destructive)]">
                    {cleanupError}
                  </div>
                )}
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  )
}

export function SettingsModal({ open, ...dialogProps }: SettingsModalProps) {
  if (!open) return null
  return <SettingsDialog {...dialogProps} />
}
