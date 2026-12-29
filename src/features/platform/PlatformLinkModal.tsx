import { Cloud, LogOut, RefreshCw, Search, X } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { UiTabs } from '@/components/ui/UiTabs'
import { PlatformLoginForm } from '@/features/platform/PlatformLoginForm'
import { PlatformTemplatesTab } from '@/features/platform/PlatformTemplatesTab'
import { PlatformTransferTabs } from '@/features/platform/PlatformTransferTabs'
import {
  formatPlatformUserLabel,
  type PlatformLinkModalProps,
} from '@/features/platform/platformTypes'
import { usePlatformLinkModal } from '@/features/platform/usePlatformLinkModal'

export type { PlatformLinkModalProps }

export function PlatformLinkModal(props: PlatformLinkModalProps) {
  const { open, status, currentFilePath, onClose } = props
  const modal = usePlatformLinkModal(props)
  const {
    baseUrl,
    username,
    password,
    rememberPassword,
    hasSavedPassword,
    mfaChallengeId,
    mfaUsername,
    mfaCode,
    trustDevice,
    setBaseUrl,
    setUsername,
    setPassword,
    setRememberPassword,
    setMfaCode,
    setTrustDevice,
    persistRememberChoice,
    activeTab,
    setActiveTab,
    submitting,
    inlineFeedback,
    tenants,
    switchingTenant,
    access,
    templates,
    templateTotal,
    templatePageNo,
    templateHasMore,
    templateKeyword,
    targets,
    channels,
    loadingRemote,
    channelCode,
    resumeFileId,
    confirmArrival,
    errorFileId,
    setChannelCode,
    setResumeFileId,
    setConfirmArrival,
    setErrorFileId,
    handleTemplateKeywordChange,
    handleClearSavedPassword,
    handleCancelMfa,
    handleLogin,
    handleVerifyMfa,
    handleLogout,
    handleSwitchTenant,
    fetchTemplatePage,
    clearTemplateSearch,
    refreshRemoteData,
    handleExportTemplateSchema,
    handleStartChunkUpload,
    handleDownloadErrors,
  } = modal

  const { isSystemTenant, canSwitchTenant, canViewTemplates, canUpload, visibleTabs, roleHint } =
    access

  if (!open) return null

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 px-4 backdrop-blur-xs"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div
        className={`flex max-h-[82vh] w-full flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl transition-[max-width,height] duration-200 ${
          status.connected ? 'h-[560px] max-w-2xl' : 'max-w-lg'
        }`}
      >
        <div className="flex items-center justify-between border-b border-[var(--border)] px-4 py-3 text-xs">
          <div className="flex items-center gap-2 font-semibold text-[var(--foreground)]">
            <Cloud
              className={`h-4 w-4 ${
                status.connected ? 'text-[var(--success)]' : 'text-[var(--muted-foreground)]'
              }`}
            />
            <span>OtterFlow 平台</span>
            {!status.connected || !canSwitchTenant ? (
              <UiBadge tone={status.connected ? 'success' : 'neutral'}>
                {status.connected
                  ? formatPlatformUserLabel(status.username, status.tenantId, true) || '已连接'
                  : '未连接'}
              </UiBadge>
            ) : (
              <div className="flex items-center gap-1.5">
                <UiBadge tone="success">{status.username}</UiBadge>
                <select
                  value={status.tenantId ?? 'system'}
                  disabled={switchingTenant || loadingRemote}
                  title={
                    tenants.find((tenant) => tenant.tenantId === status.tenantId)?.tenantName ||
                    status.tenantId ||
                    'system'
                  }
                  aria-label="切换目标租户"
                  className="ot-select !h-6 !w-auto max-w-[140px] !py-0 pr-7 pl-2 font-mono text-[11px] font-normal"
                  onChange={(event) => void handleSwitchTenant(event.target.value)}
                >
                  {isSystemTenant && <option value="system">system</option>}
                  {tenants.map((tenant) => (
                    <option key={tenant.tenantId} value={tenant.tenantId}>
                      {tenant.tenantId}
                    </option>
                  ))}
                </select>
              </div>
            )}
          </div>
          <div className="flex items-center gap-1.5">
            {status.connected && (
              <UiButton
                size="sm"
                variant="ghost"
                disabled={submitting}
                onClick={() => void handleLogout()}
              >
                <LogOut className="h-3.5 w-3.5" /> 断开
              </UiButton>
            )}
            <button
              type="button"
              className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              aria-label="关闭平台联动窗口"
              onClick={onClose}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {inlineFeedback && (
          <div
            className={`mx-4 mt-3 rounded-lg border px-3 py-2 text-xs ${
              inlineFeedback.kind === 'error'
                ? 'border-[var(--destructive)]/30 bg-[var(--destructive)]/10 text-[var(--destructive)]'
                : 'border-[var(--primary)]/25 bg-[var(--primary)]/10 text-[var(--primary)]'
            }`}
          >
            {inlineFeedback.text}
          </div>
        )}

        {!status.connected ? (
          <PlatformLoginForm
            submitting={submitting}
            hasSavedPassword={hasSavedPassword}
            mfaChallengeId={mfaChallengeId}
            mfaUsername={mfaUsername}
            baseUrl={baseUrl}
            username={username}
            password={password}
            rememberPassword={rememberPassword}
            mfaCode={mfaCode}
            trustDevice={trustDevice}
            onBaseUrlChange={setBaseUrl}
            onUsernameChange={setUsername}
            onPasswordChange={setPassword}
            onRememberPasswordChange={setRememberPassword}
            onMfaCodeChange={setMfaCode}
            onTrustDeviceChange={setTrustDevice}
            onSubmit={() => void handleLogin()}
            onSubmitMfa={() => void handleVerifyMfa()}
            onCancelMfa={() => void handleCancelMfa()}
            onClearSaved={() => void handleClearSavedPassword()}
            onRememberChange={persistRememberChoice}
          />
        ) : (
          <div className="flex min-h-0 flex-1 flex-col">
            {roleHint && (
              <div className="border-b border-[var(--warning)]/25 bg-[var(--warning)]/8 px-4 py-2 text-[11px] leading-relaxed text-[var(--warning)]">
                {roleHint}
              </div>
            )}
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)]/60 px-4 py-2.5">
              <UiTabs value={activeTab} items={visibleTabs} onChange={setActiveTab} />
              <div className="flex items-center gap-2">
                {activeTab === 'templates' && (
                  <div className="relative w-48">
                    <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[var(--muted-foreground)]" />
                    <input
                      value={templateKeyword}
                      onChange={(event) => handleTemplateKeywordChange(event.target.value)}
                      onKeyDown={(event) => {
                        if (event.key === 'Enter') void fetchTemplatePage(1)
                      }}
                      type="text"
                      placeholder="搜索模板名称或编码…"
                      className="ot-input !h-7 w-full pr-7 pl-7 text-xs"
                    />
                    {templateKeyword && (
                      <button
                        type="button"
                        aria-label="清空搜索"
                        className="absolute top-1/2 right-1.5 inline-flex h-5 w-5 -translate-y-1/2 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
                        onClick={clearTemplateSearch}
                      >
                        <X className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                )}
                {(canViewTemplates || canUpload) && (
                  <UiButton
                    size="sm"
                    variant="secondary"
                    disabled={loadingRemote}
                    onClick={() => void refreshRemoteData()}
                  >
                    <RefreshCw
                      className={`h-3.5 w-3.5 motion-reduce:animate-none ${loadingRemote ? 'animate-spin' : ''}`}
                    />{' '}
                    刷新
                  </UiButton>
                )}
              </div>
            </div>

            {activeTab === 'templates' ? (
              <PlatformTemplatesTab
                items={templates}
                total={templateTotal}
                pageNo={templatePageNo}
                pageSize={15}
                hasMore={templateHasMore}
                loading={loadingRemote}
                keyword={templateKeyword}
                onExportSchema={(tpl) => void handleExportTemplateSchema(tpl)}
                onPageChange={(pageNo) => void fetchTemplatePage(pageNo)}
              />
            ) : (
              <div className="flex-1 overflow-y-auto p-4 text-xs">
                <PlatformTransferTabs
                  mode={activeTab === 'upload' ? 'upload' : 'errors'}
                  currentFilePath={currentFilePath}
                  channels={channels}
                  targets={targets}
                  submitting={submitting}
                  channelCode={channelCode}
                  resumeFileId={resumeFileId}
                  confirmArrival={confirmArrival}
                  errorFileId={errorFileId}
                  onChannelCodeChange={setChannelCode}
                  onResumeFileIdChange={setResumeFileId}
                  onConfirmArrivalChange={setConfirmArrival}
                  onErrorFileIdChange={setErrorFileId}
                  onStartUpload={() => void handleStartChunkUpload()}
                  onDownloadErrors={() => void handleDownloadErrors()}
                />
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  )
}
