import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Copy,
  Download,
  FolderPlus,
  RefreshCw,
  ShieldCheck,
  Stethoscope,
  Terminal,
  Trash2,
  X,
  XCircle,
} from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { MCP_HOST_OPTIONS, useMcpSetup } from '@/hooks/useMcpSetup'
import type { McpDataLevel } from '@/types/ops'
import type { CliInstallStatus } from '@/types/toolkit'

export { MCP_ALLOW_DIRS_STORAGE_KEY } from '@/hooks/useMcpSetup'

export interface McpSetupSectionProps {
  cliStatus: CliInstallStatus | null
  cliBusy: boolean
  onInstallCli: () => void
}

const DATA_LEVEL_OPTIONS: ReadonlyArray<{ id: McpDataLevel; label: string }> = [
  { id: 'MASKED', label: '脱敏 (推荐)' },
  { id: 'METADATA', label: '仅元数据' },
  { id: 'RAW', label: '原文 (仍去凭据)' },
]

const SEG_BASE =
  'inline-flex min-h-7 cursor-pointer items-center rounded-md px-2.5 py-1 text-[11px] transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 disabled:cursor-not-allowed disabled:opacity-45'
const SEG_ON = 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-xs'
const SEG_OFF = 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'

/** 桌面端「设置 → AI 接入 (MCP)」纯离线配置与自检向导。 */
export function McpSetupSection({ cliStatus, cliBusy, onInstallCli }: McpSetupSectionProps) {
  const mcp = useMcpSetup(cliStatus)
  const extraPreviewWarnings = (mcp.preview?.warnings ?? []).filter(
    (msg) => !(mcp.dataLevel === 'RAW' && /RAW|原文/i.test(msg)),
  )

  return (
    <div className="flex flex-col gap-3">
      {/* 顶部离线边界徽标与 CLI 安装提示 */}
      <div className="ot-tile flex flex-col gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <UiBadge tone="success">
            <ShieldCheck className="h-3 w-3" /> 纯本地 stdio · 零联网 · 仅只读分析
          </UiBadge>
          <span className="text-[11px] text-[var(--muted-foreground)]">
            不内置大模型，仅向本机宿主暴露只读工具
          </span>
        </div>
        {cliStatus && !cliStatus.installed && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-[var(--warning)]/35 bg-[var(--warning)]/10 px-2.5 py-1.5 text-[11px] text-[var(--foreground)]">
            <span className="inline-flex items-center gap-1.5">
              <Terminal className="h-3.5 w-3.5 shrink-0 text-[var(--warning)]" />
              尚未安装 <code className="font-mono">ottok</code> 命令行，建议先安装以便宿主调用。
            </span>
            <UiButton
              variant="primary"
              size="sm"
              disabled={cliBusy || !cliStatus.sourceFound}
              onClick={onInstallCli}
            >
              <Download className="h-3.5 w-3.5" /> 安装命令行
            </UiButton>
          </div>
        )}
      </div>

      {/* 1. 授权目录 */}
      <div className="ot-tile flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-medium text-[var(--foreground)]">授权访问目录</span>
          <UiButton size="sm" onClick={() => void mcp.addAllowDir()}>
            <FolderPlus className="h-3.5 w-3.5" /> 添加目录
          </UiButton>
        </div>
        {mcp.allowDirs.length === 0 ? (
          <p className="text-[11px] text-[var(--muted-foreground)]">
            请先添加至少一个本地目录（严格路径围栏，禁止无限制路径访问）。
          </p>
        ) : (
          <ul className="flex flex-col gap-1.5">
            {mcp.allowDirs.map((dir) => (
              <li
                key={dir}
                className="flex items-center justify-between gap-2 rounded-md border border-[var(--border)] bg-[var(--card)] px-2.5 py-1"
              >
                <span className="truncate font-mono text-[11px] text-[var(--foreground)]">
                  {dir}
                </span>
                <button
                  type="button"
                  aria-label={`移除目录 ${dir}`}
                  className="inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--destructive)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                  onClick={() => mcp.removeAllowDir(dir)}
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      {/* 2. 数据脱敏等级 */}
      <div className="ot-tile flex flex-col gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-xs font-medium text-[var(--foreground)]">数据脱敏等级</span>
          <div className="inline-flex items-center gap-1 rounded-lg bg-[var(--muted)] p-0.5">
            {DATA_LEVEL_OPTIONS.map((opt) => (
              <button
                key={opt.id}
                type="button"
                aria-pressed={mcp.dataLevel === opt.id}
                className={`${SEG_BASE} ${mcp.dataLevel === opt.id ? SEG_ON : SEG_OFF}`}
                onClick={() => mcp.setDataLevel(opt.id)}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>
        {mcp.dataLevel === 'RAW' && (
          <div
            role="alert"
            className="flex items-start gap-2 rounded-md border border-[var(--warning)]/35 bg-[var(--warning)]/10 px-2.5 py-1.5 text-[11px] leading-relaxed text-[var(--foreground)]"
          >
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--warning)]" />
            <span>
              RAW 原文模式会向本机 AI
              宿主返回未脱敏业务字段（凭据与令牌仍强制脱敏），请仅在可信本地环境使用。
            </span>
          </div>
        )}
      </div>

      {/* 3. 宿主与作用域 */}
      <div className="ot-tile flex flex-col gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-xs font-medium text-[var(--foreground)]">目标 AI 宿主</span>
          <div className="inline-flex items-center gap-1 rounded-lg bg-[var(--muted)] p-0.5">
            <button
              type="button"
              aria-pressed={mcp.effectiveScope === 'user'}
              className={`${SEG_BASE} ${mcp.effectiveScope === 'user' ? SEG_ON : SEG_OFF}`}
              onClick={() => mcp.setScope('user')}
            >
              全局用户
            </button>
            <button
              type="button"
              disabled={!mcp.supportsProject}
              aria-pressed={mcp.effectiveScope === 'project'}
              title={
                mcp.supportsProject ? undefined : `${mcp.selectedMeta.label} 仅支持全局用户配置`
              }
              className={`${SEG_BASE} ${mcp.effectiveScope === 'project' ? SEG_ON : SEG_OFF}`}
              onClick={() => mcp.supportsProject && mcp.setScope('project')}
            >
              项目目录
            </button>
          </div>
        </div>
        <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-4">
          {MCP_HOST_OPTIONS.map((item) => {
            const configured = Boolean(mcp.hostStatuses.find((s) => s.host === item.id)?.configured)
            const active = mcp.host === item.id
            return (
              <button
                key={item.id}
                type="button"
                aria-pressed={active}
                className={`inline-flex min-h-8 cursor-pointer items-center justify-center gap-1.5 rounded-lg border px-2 py-1 text-xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                  active
                    ? 'border-[var(--primary)]/45 bg-[var(--primary)]/10 font-medium text-[var(--primary)]'
                    : 'border-[var(--border)] bg-[var(--card)] text-[var(--foreground)] hover:bg-[var(--muted)]/60'
                }`}
                onClick={() => mcp.selectHost(item.id)}
              >
                {configured && (
                  <span
                    className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--success)]"
                    aria-label="已配置"
                  />
                )}
                <span className="truncate">{item.label}</span>
              </button>
            )
          })}
        </div>
        {mcp.supportsAutoApply && mcp.selectedStatus?.configured && (
          <div className="flex flex-wrap items-center gap-2 text-[11px] text-[var(--muted-foreground)]">
            <UiBadge tone="success">已配置</UiBadge>
            <span className="truncate font-mono">{mcp.selectedStatus.configPath}</span>
          </div>
        )}
        {!mcp.supportsAutoApply && (
          <p className="text-[11px] leading-relaxed text-[var(--muted-foreground)]">
            适用于 Cherry Studio、Cline、Claude Desktop 等支持 DeepSeek 及任意模型的标准 stdio MCP
            客户端，复制下方 JSON 粘贴即可。
          </p>
        )}
        {mcp.selectedStatus?.parseError && (
          <div className="rounded-md bg-[var(--destructive)]/10 px-2.5 py-1.5 text-[11px] text-[var(--destructive)]">
            配置解析异常：{mcp.selectedStatus.parseError}
          </div>
        )}
        {mcp.effectiveScope === 'project' && (
          <div className="flex items-center justify-between gap-2 rounded-md border border-[var(--border)] bg-[var(--card)] px-2.5 py-1.5">
            <span className="truncate font-mono text-[11px] text-[var(--foreground)]">
              {mcp.projectDir ?? '请选择项目根目录…'}
            </span>
            <UiButton size="sm" onClick={() => void mcp.pickProjectDir()}>
              选择项目目录
            </UiButton>
          </div>
        )}
      </div>

      {/* 4. 配置预览与操作 */}
      <div className="ot-tile flex flex-col gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <span className="text-xs font-medium text-[var(--foreground)]">配置预览</span>
            {mcp.preview && <UiBadge tone="neutral">{mcp.preview.format.toUpperCase()}</UiBadge>}
          </div>
          {mcp.preview && mcp.supportsAutoApply && mcp.preview.configPath && (
            <span className="truncate font-mono text-[11px] text-[var(--muted-foreground)]">
              {mcp.preview.configPath}
            </span>
          )}
        </div>
        {mcp.previewLoading && (
          <div className="text-[11px] text-[var(--muted-foreground)]">正在生成配置预览…</div>
        )}
        {mcp.previewError && (
          <div className="rounded-md bg-[var(--destructive)]/10 px-2.5 py-1.5 text-[11px] text-[var(--destructive)]">
            {mcp.previewError}
          </div>
        )}
        {mcp.preview && (
          <>
            {extraPreviewWarnings.length > 0 && (
              <div
                role="alert"
                className="flex flex-col gap-1 rounded-md border border-[var(--warning)]/35 bg-[var(--warning)]/10 px-2.5 py-1.5 text-[11px] leading-relaxed text-[var(--foreground)]"
              >
                {extraPreviewWarnings.map((warning) => (
                  <div key={warning} className="flex items-start gap-1.5">
                    <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--warning)]" />
                    <span>{warning}</span>
                  </div>
                ))}
              </div>
            )}
            <pre className="max-h-36 overflow-auto rounded-lg border border-[var(--border)] bg-[var(--background)] p-2.5 font-mono text-[11px] leading-relaxed text-[var(--foreground)]">
              {mcp.preview.snippet}
            </pre>
            {mcp.preview.cliCommand && (
              <div className="flex items-center justify-between gap-2 rounded-md border border-[var(--border)] bg-[var(--card)] px-2.5 py-1">
                <code className="truncate font-mono text-[11px] text-[var(--muted-foreground)]">
                  {mcp.preview.cliCommand}
                </code>
                <UiButton
                  variant="ghost"
                  size="sm"
                  onClick={() => void mcp.copyText(mcp.preview?.cliCommand ?? '', 'cli')}
                >
                  {mcp.copiedTarget === 'cli' ? (
                    <Check className="h-3.5 w-3.5 text-[var(--success)]" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                  {mcp.copiedTarget === 'cli' ? '已复制命令' : '复制命令'}
                </UiButton>
              </div>
            )}
          </>
        )}
        <div className="flex flex-wrap items-center gap-2 pt-0.5">
          <UiButton
            size="sm"
            disabled={!mcp.preview}
            onClick={() => mcp.preview && void mcp.copyText(mcp.preview.snippet, 'snippet')}
          >
            {mcp.copiedTarget === 'snippet' ? (
              <Check className="h-3.5 w-3.5 text-[var(--success)]" />
            ) : (
              <Copy className="h-3.5 w-3.5" />
            )}
            {mcp.copiedTarget === 'snippet' ? '已复制' : '复制配置'}
          </UiButton>
          {mcp.supportsAutoApply && (
            <UiButton
              variant="primary"
              size="sm"
              disabled={!mcp.readyForConfig || mcp.applyBusy}
              onClick={() => void mcp.applyConfig()}
            >
              一键写入配置
            </UiButton>
          )}
          {mcp.supportsAutoApply && mcp.isCurrentConfigured && (
            <UiButton
              variant="destructive"
              size="sm"
              disabled={
                mcp.applyBusy || (mcp.effectiveScope === 'project' && !mcp.effectiveProjectDir)
              }
              onClick={() => void mcp.uninstallConfig()}
            >
              <Trash2 className="h-3.5 w-3.5" /> 移除配置
            </UiButton>
          )}
          <UiButton
            size="sm"
            disabled={mcp.allowDirs.length === 0 || mcp.doctorBusy}
            onClick={() => void mcp.runDoctor()}
          >
            {mcp.doctorBusy ? (
              <RefreshCw className="h-3.5 w-3.5 animate-spin motion-reduce:animate-none" />
            ) : (
              <Stethoscope className="h-3.5 w-3.5" />
            )}
            运行自检 (Doctor)
          </UiButton>
        </div>
        {mcp.feedback && (
          <div
            className={`flex flex-col gap-0.5 rounded-md px-2.5 py-1.5 text-[11px] ${
              mcp.feedback.kind === 'error'
                ? 'bg-[var(--destructive)]/10 text-[var(--destructive)]'
                : 'bg-[var(--success)]/12 text-[var(--success)]'
            }`}
          >
            <span>{mcp.feedback.text}</span>
            {mcp.feedback.backupPath && (
              <span className="font-mono text-[11px] text-[var(--muted-foreground)]">
                原配置已备份：{mcp.feedback.backupPath}
              </span>
            )}
            {mcp.feedback.warnings?.map((warning) => (
              <span
                key={warning}
                className="flex items-start gap-1 text-[11px] text-[var(--warning)]"
              >
                <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                <span>{warning}</span>
              </span>
            ))}
          </div>
        )}
      </div>

      {/* 5. Doctor 自检结果 */}
      {mcp.doctorError && (
        <div className="rounded-md bg-[var(--destructive)]/10 px-2.5 py-1.5 text-[11px] text-[var(--destructive)]">
          自检失败：{mcp.doctorError}
        </div>
      )}
      {mcp.doctorReport && (
        <div className="ot-tile flex flex-col gap-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <UiBadge tone={mcp.doctorReport.ok ? 'success' : 'destructive'}>
                {mcp.doctorReport.ok ? '自检通过' : '发现异常'}
              </UiBadge>
              <span className="font-mono text-[11px] tabular text-[var(--foreground)]">
                只读工具 {mcp.doctorReport.toolCount}/{mcp.doctorReport.expectedToolCount}
              </span>
              {mcp.doctorReport.protocolVersion && (
                <span className="font-mono text-[11px] text-[var(--muted-foreground)]">
                  MCP {mcp.doctorReport.protocolVersion}
                </span>
              )}
            </div>
            <span className="truncate font-mono text-[11px] text-[var(--muted-foreground)]">
              {mcp.doctorReport.binaryPath}
            </span>
          </div>
          <ul className="flex flex-col gap-1">
            {mcp.doctorReport.checks.map((check) => (
              <li key={check.id} className="flex items-start gap-2 text-[11px]">
                {check.ok ? (
                  <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--success)]" />
                ) : (
                  <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--destructive)]" />
                )}
                <span className="shrink-0 font-medium text-[var(--foreground)]">{check.label}</span>
                <span className="truncate font-mono text-[var(--muted-foreground)]">
                  {check.detail}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  )
}
