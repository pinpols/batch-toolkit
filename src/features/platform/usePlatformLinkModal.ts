import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'

import type {
  PlatformFeedback,
  PlatformLinkModalProps,
  PlatformTab,
} from '@/features/platform/platformTypes'
import {
  resolvePlatformRoleAccess,
  usePlatformCredentials,
} from '@/features/platform/usePlatformCredentials'
import { usePlatformRemoteData } from '@/features/platform/usePlatformRemoteData'
import { usePlatformSessionSync } from '@/features/platform/usePlatformSessionSync'
import { useStateRef } from '@/hooks/useStateRef'
import { platformLogout } from '@/lib/ipc'
import {
  exportPlatformTemplateSchema,
  runPlatformChunkUpload,
  runPlatformErrorDownload,
} from '@/lib/platformActions'
import { useTaskQueueStore } from '@/stores/taskQueue'
import type {
  DeepLinkPayload,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
} from '@/types/toolkit'

/**
 * 平台联动弹窗总控 Hook：编排认证/MFA、DeepLink 打开生命周期与分片直投/错误下载操作，
 * 租户作用域远端数据查询与缓存隔离委托给 `usePlatformRemoteData`。
 */
export function usePlatformLinkModal(props: PlatformLinkModalProps) {
  const { open, status, deepLink, onStatusChange } = props
  const propsRef = useRef(props)
  useLayoutEffect(() => {
    propsRef.current = props
  })
  const { statusRef, applyStatusToParent } = usePlatformSessionSync(status, onStatusChange)

  const credentials = usePlatformCredentials()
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
    resetMfaState,
    cancelMfa,
    hydrateSavedPassword,
    clearSavedPassword,
    submitCredentials,
    submitMfa,
  } = credentials

  const [activeTab, setActiveTab] = useState<PlatformTab>('templates')
  const [tabDeepLink, setTabDeepLink] = useState<DeepLinkPayload | null>(null)
  if (deepLink && tabDeepLink !== deepLink) {
    setTabDeepLink(deepLink)
    if (deepLink.action === 'upload') setActiveTab('upload')
    else if (deepLink.action === 'errors') setActiveTab('errors')
    else if (deepLink.action === 'template') setActiveTab('templates')
  }
  const [submitting, setSubmitting] = useState(false)
  const [inlineFeedback, inlineFeedbackRef, setInlineFeedback] =
    useStateRef<PlatformFeedback | null>(null)

  const remote = usePlatformRemoteData({
    statusRef,
    applyStatusToParent,
    inlineFeedbackRef,
    setInlineFeedback,
  })
  const {
    tenants,
    setTenants,
    templatesRef,
    setTemplateKeyword,
    setTemplatePageNo,
    channelCodeRef,
    setChannelCode,
    resumeFileIdRef,
    confirmArrivalRef,
    errorFileIdRef,
    setErrorFileId,
    invalidateRemoteRequests,
    clearTenantScopedData,
    refreshRemoteData,
    fetchTemplatePage,
  } = remote

  const uploadInFlightRef = useRef(false)
  const processedDeepLinkRef = useRef<DeepLinkPayload | null>(null)
  const prevOpenRef = useRef(false)

  const access = useMemo(
    () => resolvePlatformRoleAccess(status, tenants.length),
    [status, tenants.length],
  )
  const visibleTabs = access.visibleTabs
  const effectiveTab: PlatformTab = visibleTabs.some((tab) => tab.id === activeTab)
    ? activeTab
    : (visibleTabs[0]?.id ?? 'errors')

  const applyAuthenticatedOutcome = useCallback(
    (session: PlatformSessionStatus, mustChangePassword: boolean) => {
      setInlineFeedback(
        mustChangePassword
          ? { kind: 'info', text: '平台提示当前密码需要更新，建议尽快在 Web 控制台修改密码。' }
          : null,
      )
      applyStatusToParent(session)
      void refreshRemoteData(session)
    },
    [applyStatusToParent, refreshRemoteData, setInlineFeedback],
  )

  const handleClearSavedPassword = useCallback(async () => {
    await clearSavedPassword()
    setInlineFeedback({
      kind: 'info',
      text: '已从系统钥匙串清除该账号的保存密码与可信设备令牌',
    })
  }, [clearSavedPassword, setInlineFeedback])

  const handleCancelMfa = useCallback(async () => {
    setInlineFeedback(null)
    await cancelMfa()
  }, [cancelMfa, setInlineFeedback])

  const handleLogin = useCallback(async () => {
    setInlineFeedback(null)
    setSubmitting(true)
    try {
      const outcome = await submitCredentials()
      if (outcome) applyAuthenticatedOutcome(outcome.session, outcome.mustChangePassword)
    } catch (error) {
      setInlineFeedback({
        kind: 'error',
        text: error instanceof Error ? error.message : String(error),
      })
    } finally {
      setSubmitting(false)
    }
  }, [applyAuthenticatedOutcome, setInlineFeedback, submitCredentials])

  const handleVerifyMfa = useCallback(async () => {
    setInlineFeedback(null)
    setSubmitting(true)
    try {
      const outcome = await submitMfa()
      if (outcome) applyAuthenticatedOutcome(outcome.session, outcome.mustChangePassword)
    } catch (error) {
      setInlineFeedback({
        kind: 'error',
        text: error instanceof Error ? error.message : String(error),
      })
    } finally {
      setSubmitting(false)
    }
  }, [applyAuthenticatedOutcome, setInlineFeedback, submitMfa])

  const handleLogout = useCallback(async () => {
    setInlineFeedback(null)
    invalidateRemoteRequests()
    setSubmitting(true)
    try {
      const next = await platformLogout()
      setTenants([])
      clearTenantScopedData()
      setTemplateKeyword('')
      applyStatusToParent(next)
      propsRef.current.onNotify('info', '已断开平台连接，恢复纯离线模式')
      void hydrateSavedPassword()
    } catch (error) {
      setInlineFeedback({ kind: 'error', text: String(error) })
    } finally {
      setSubmitting(false)
    }
  }, [
    applyStatusToParent,
    clearTenantScopedData,
    hydrateSavedPassword,
    invalidateRemoteRequests,
    setInlineFeedback,
    setTemplateKeyword,
    setTenants,
  ])

  const handleExportTemplateSchema = useCallback(
    async (tpl: PlatformFileTemplateSummary) => {
      setInlineFeedback(null)
      try {
        const message = await exportPlatformTemplateSchema(tpl)
        if (message) setInlineFeedback({ kind: 'info', text: message })
      } catch (error) {
        setInlineFeedback({ kind: 'error', text: String(error) })
      }
    },
    [setInlineFeedback],
  )

  const handleStartChunkUpload = useCallback(async () => {
    setInlineFeedback(null)
    // 禁止并发重复启动平台分片直投，避免任务槽位竞争与进度串号
    if (uploadInFlightRef.current || useTaskQueueStore.getState().tasksByModule.platform) {
      setInlineFeedback({
        kind: 'error',
        text: '当前已有平台分片直投任务正在运行，请等待完成后再发起',
      })
      return
    }
    // 每次上传在独立闭包内捕获自己的 taskId，杜绝跨上传任务的 ref 覆盖串号
    let localTaskId: string | null = null
    const validationError = await runPlatformChunkUpload({
      currentFilePath: propsRef.current.currentFilePath,
      channelCode: channelCodeRef.current,
      resumeFileId: resumeFileIdRef.current,
      confirmArrival: confirmArrivalRef.current,
      onStart: (taskId, label, inputPath) => {
        localTaskId = taskId
        uploadInFlightRef.current = true
        propsRef.current.onTaskStart(taskId, label, inputPath)
        propsRef.current.onClose()
      },
      onProgress: (progress) => {
        if (localTaskId) propsRef.current.onTaskProgress(localTaskId, progress)
      },
      onNotify: (kind, message) => propsRef.current.onNotify(kind, message),
      onEnd: (outcome) => {
        uploadInFlightRef.current = false
        const finishedTaskId = localTaskId
        localTaskId = null
        if (finishedTaskId) propsRef.current.onTaskEnd(finishedTaskId, outcome)
      },
    })
    if (validationError) {
      setInlineFeedback({ kind: 'error', text: validationError })
    }
  }, [channelCodeRef, confirmArrivalRef, resumeFileIdRef, setInlineFeedback])

  const handleDownloadErrors = useCallback(async () => {
    setInlineFeedback(null)
    setSubmitting(true)
    try {
      const result = await runPlatformErrorDownload(errorFileIdRef.current)
      if (!result) return
      propsRef.current.onNotify('info', result.message)
      propsRef.current.onOpenLocalFile(result.savedPath)
      propsRef.current.onClose()
    } catch (error) {
      setInlineFeedback({
        kind: 'error',
        text: error instanceof Error ? error.message : String(error),
      })
    } finally {
      setSubmitting(false)
    }
  }, [errorFileIdRef, setInlineFeedback])

  useEffect(() => {
    if (!deepLink || processedDeepLinkRef.current === deepLink) return
    processedDeepLinkRef.current = deepLink
    if (deepLink.server && deepLink.server.trim() !== baseUrl.trim()) {
      setBaseUrl(deepLink.server.trim())
      // 仅当弹窗已处于打开状态时才由此处触发回填；若同一次渲染刚打开弹窗，交由下方 justOpened 统一回填一次
      if (open && prevOpenRef.current && !statusRef.current.connected) {
        void hydrateSavedPassword()
      }
    }
    if (deepLink.channelCode) setChannelCode(deepLink.channelCode)
    if (deepLink.fileId) setErrorFileId(String(deepLink.fileId))
    const nextTemplateCode = deepLink.templateCode?.trim() ?? ''
    // 编辑框中的地址可能已改变，查询仍会走已登录的会话。
    const session = statusRef.current
    const targetServer = deepLink.server?.trim().replace(/\/+$/, '')
    const matchesSession =
      !session.connected || !targetServer || targetServer === session.baseUrl?.replace(/\/+$/, '')
    if (deepLink.action === 'template' && nextTemplateCode && matchesSession) {
      setTemplateKeyword(nextTemplateCode)
      setTemplatePageNo(1)
      // 已连接且已有缓存列表或弹窗已打开时立即按深链模板编码重查；冷启动或未登录时交由后续 refreshRemoteData 自动带入 keyword
      if (
        statusRef.current.connected &&
        (templatesRef.current.length > 0 || (open && prevOpenRef.current))
      ) {
        void fetchTemplatePage(1)
      }
    }
  }, [
    baseUrl,
    deepLink,
    fetchTemplatePage,
    hydrateSavedPassword,
    open,
    setBaseUrl,
    setChannelCode,
    setErrorFileId,
    setTemplateKeyword,
    setTemplatePageNo,
    statusRef,
    templatesRef,
  ])

  useEffect(() => {
    const justOpened = open && !prevOpenRef.current
    prevOpenRef.current = open
    if (!justOpened) return
    setInlineFeedback(null)
    const live = statusRef.current
    if (live.connected && templatesRef.current.length === 0) {
      void refreshRemoteData()
    } else if (!live.connected) {
      resetMfaState()
      void hydrateSavedPassword()
    }
  }, [
    hydrateSavedPassword,
    open,
    refreshRemoteData,
    resetMfaState,
    setInlineFeedback,
    statusRef,
    templatesRef,
  ])

  return {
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
    activeTab: effectiveTab,
    setActiveTab,
    submitting,
    inlineFeedback,
    tenants: remote.tenants,
    switchingTenant: remote.switchingTenant,
    access,
    templates: remote.templates,
    templateTotal: remote.templateTotal,
    templatePageNo: remote.templatePageNo,
    templateHasMore: remote.templateHasMore,
    templateKeyword: remote.templateKeyword,
    targets: remote.targets,
    channels: remote.channels,
    loadingRemote: remote.loadingRemote,
    channelCode: remote.channelCode,
    resumeFileId: remote.resumeFileId,
    confirmArrival: remote.confirmArrival,
    errorFileId: remote.errorFileId,
    setChannelCode: remote.setChannelCode,
    setResumeFileId: remote.setResumeFileId,
    setConfirmArrival: remote.setConfirmArrival,
    setErrorFileId: remote.setErrorFileId,
    handleTemplateKeywordChange: remote.handleTemplateKeywordChange,
    handleClearSavedPassword,
    handleCancelMfa,
    handleLogin,
    handleVerifyMfa,
    handleLogout,
    handleSwitchTenant: remote.handleSwitchTenant,
    fetchTemplatePage: remote.fetchTemplatePage,
    clearTemplateSearch: remote.clearTemplateSearch,
    refreshRemoteData: remote.refreshRemoteData,
    handleExportTemplateSchema,
    handleStartChunkUpload,
    handleDownloadErrors,
  }
}
