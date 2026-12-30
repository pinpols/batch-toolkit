import { useCallback, useEffect, useRef, useState } from 'react'
import type { MutableRefObject } from 'react'

import {
  canViewTemplatesFor,
  EMPTY_TEMPLATE_PAGE,
  isSameAccountInSystemTenant,
  isSamePlatformSession,
  TEMPLATE_PAGE_SIZE,
  type PlatformFeedback,
} from '@/features/platform/platformTypes'
import { useStateRef } from '@/hooks/useStateRef'
import { platformListUploadTargets } from '@/lib/ipc'
import { platformListTemplates, platformListTenants, platformSwitchTenant } from '@/lib/ipcOps'
import type {
  PlatformChannelSummary,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
  PlatformTenantSummary,
  PlatformUploadTarget,
} from '@/types/toolkit'

interface UsePlatformRemoteDataParams {
  statusRef: MutableRefObject<PlatformSessionStatus>
  applyStatusToParent: (next: PlatformSessionStatus) => void
  inlineFeedbackRef: MutableRefObject<PlatformFeedback | null>
  setInlineFeedback: (next: PlatformFeedback | null) => void
}

/**
 * 租户作用域内的平台远端数据查询与缓存隔离：
 * 统一管理租户列表、模板分页与防抖检索、上传通道目标、请求序号防乱序及切租户/登出清理。
 */
export function usePlatformRemoteData({
  statusRef,
  applyStatusToParent,
  inlineFeedbackRef,
  setInlineFeedback,
}: UsePlatformRemoteDataParams) {
  const [tenants, setTenants] = useState<PlatformTenantSummary[]>([])
  const [switchingTenant, setSwitchingTenant] = useState(false)
  const [templates, templatesRef, setTemplates] = useStateRef<PlatformFileTemplateSummary[]>([])
  const [templateTotal, setTemplateTotal] = useState(0)
  const [templatePageNo, templatePageNoRef, setTemplatePageNo] = useStateRef(1)
  const [templateHasMore, setTemplateHasMore] = useState(false)
  const [templateKeyword, templateKeywordRef, setTemplateKeyword] = useStateRef('')

  const [targets, setTargets] = useState<PlatformUploadTarget[]>([])
  const [channels, setChannels] = useState<PlatformChannelSummary[]>([])
  const [loadingRemote, setLoadingRemote] = useState(false)

  const [channelCode, channelCodeRef, setChannelCode] = useStateRef('')
  const [resumeFileId, resumeFileIdRef, setResumeFileId] = useStateRef('')
  const [confirmArrival, confirmArrivalRef, setConfirmArrival] = useStateRef(true)
  const [errorFileId, errorFileIdRef, setErrorFileId] = useStateRef('')

  const searchTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const remoteReqSeqRef = useRef(0)

  const invalidateRemoteRequests = useCallback(() => {
    remoteReqSeqRef.current += 1
  }, [])

  const clearTenantScopedData = useCallback(() => {
    if (searchTimerRef.current !== null) {
      clearTimeout(searchTimerRef.current)
      searchTimerRef.current = null
    }
    setTemplates([])
    setTemplateTotal(0)
    setTemplatePageNo(1)
    setTemplateHasMore(false)
    setTargets([])
    setChannels([])
    setChannelCode('')
    setResumeFileId('')
    setErrorFileId('')
    setInlineFeedback(null)
  }, [
    setChannelCode,
    setErrorFileId,
    setInlineFeedback,
    setResumeFileId,
    setTemplatePageNo,
    setTemplates,
  ])

  const refreshRemoteData = useCallback(
    async function refreshRemoteData(
      overrideStatus?: PlatformSessionStatus,
      loadTenants = true,
    ): Promise<void> {
      let current = overrideStatus ?? statusRef.current
      if (!current.connected) return
      const reqSeq = ++remoteReqSeqRef.current
      const auths = new Set(current.authorities ?? [])
      const allowSwitch = auths.has('ROLE_ADMIN') || auths.has('ROLE_AUDITOR')
      setLoadingRemote(true)
      if (inlineFeedbackRef.current?.kind === 'error') setInlineFeedback(null)
      try {
        if (allowSwitch && loadTenants) {
          const tenantList = await platformListTenants()
          if (
            reqSeq !== remoteReqSeqRef.current ||
            !isSamePlatformSession(statusRef.current, current)
          )
            return
          setTenants(tenantList)
          // 平台超管/审计首次登录后自动切到第一个启用中的业务租户，避免停留在空 system 作用域
          if (!current.tenantId || current.tenantId === 'system') {
            const firstBiz =
              tenantList.find((t) => t.tenantId !== 'system' && t.status === 'ACTIVE') ??
              tenantList.find((t) => t.tenantId !== 'system')
            if (firstBiz) {
              const beforeSwitch = current
              const switched = await platformSwitchTenant(firstBiz.tenantId)
              if (reqSeq !== remoteReqSeqRef.current) {
                const sameAccountStillInSystem = isSameAccountInSystemTenant(
                  statusRef.current,
                  beforeSwitch,
                )
                if (!sameAccountStillInSystem) return
                applyStatusToParent(switched)
                void refreshRemoteData(switched, false)
                return
              }
              current = switched
              applyStatusToParent(current)
            }
          }
        }
        const sysTenant = !current.tenantId || current.tenantId === 'system'
        const allowTemplates =
          auths.has('ROLE_ADMIN') || auths.has('ROLE_TENANT_ADMIN') || auths.has('ROLE_AUDITOR')
        const allowUpload =
          (auths.has('ROLE_TENANT_ADMIN') || auths.has('ROLE_ADMIN')) && !sysTenant
        const [tplPage, uploadMeta] = await Promise.all([
          allowTemplates
            ? platformListTemplates(
                templateKeywordRef.current,
                templatePageNoRef.current,
                TEMPLATE_PAGE_SIZE,
              )
            : Promise.resolve(EMPTY_TEMPLATE_PAGE),
          allowUpload
            ? platformListUploadTargets()
            : Promise.resolve([[], []] as [PlatformUploadTarget[], PlatformChannelSummary[]]),
        ])
        if (
          reqSeq !== remoteReqSeqRef.current ||
          !isSamePlatformSession(statusRef.current, current)
        )
          return
        setTemplates(tplPage.items)
        setTemplateTotal(tplPage.total)
        setTemplatePageNo(tplPage.pageNo)
        setTemplateHasMore(tplPage.hasMore)
        setTargets(uploadMeta[0])
        setChannels(uploadMeta[1])
        if (!channelCodeRef.current && uploadMeta[1][0]) {
          setChannelCode(uploadMeta[1][0].channelCode)
        }
      } catch (error) {
        if (reqSeq === remoteReqSeqRef.current) {
          setInlineFeedback({ kind: 'error', text: String(error) })
        }
      } finally {
        if (reqSeq === remoteReqSeqRef.current) setLoadingRemote(false)
      }
    },
    [
      applyStatusToParent,
      channelCodeRef,
      inlineFeedbackRef,
      setChannelCode,
      setInlineFeedback,
      setTemplatePageNo,
      setTemplates,
      statusRef,
      templateKeywordRef,
      templatePageNoRef,
    ],
  )

  const fetchTemplatePage = useCallback(
    async (pageNo = 1) => {
      const current = statusRef.current
      if (!current.connected || !canViewTemplatesFor(current)) return
      const reqSeq = ++remoteReqSeqRef.current
      const expected = current
      setLoadingRemote(true)
      if (inlineFeedbackRef.current?.kind === 'error') setInlineFeedback(null)
      try {
        const page = await platformListTemplates(
          templateKeywordRef.current,
          pageNo,
          TEMPLATE_PAGE_SIZE,
        )
        if (
          reqSeq !== remoteReqSeqRef.current ||
          !isSamePlatformSession(statusRef.current, expected)
        )
          return
        setTemplates(page.items)
        setTemplateTotal(page.total)
        setTemplatePageNo(page.pageNo)
        setTemplateHasMore(page.hasMore)
      } catch (error) {
        if (reqSeq === remoteReqSeqRef.current) {
          setInlineFeedback({ kind: 'error', text: String(error) })
        }
      } finally {
        if (reqSeq === remoteReqSeqRef.current) setLoadingRemote(false)
      }
    },
    [
      inlineFeedbackRef,
      setInlineFeedback,
      setTemplatePageNo,
      setTemplates,
      statusRef,
      templateKeywordRef,
    ],
  )

  const scheduleTemplateSearch = useCallback(() => {
    if (searchTimerRef.current !== null) clearTimeout(searchTimerRef.current)
    searchTimerRef.current = setTimeout(() => {
      searchTimerRef.current = null
      void fetchTemplatePage(1)
    }, 260)
  }, [fetchTemplatePage])

  const handleTemplateKeywordChange = useCallback(
    (value: string) => {
      setTemplateKeyword(value)
      scheduleTemplateSearch()
    },
    [scheduleTemplateSearch, setTemplateKeyword],
  )

  const clearTemplateSearch = useCallback(() => {
    if (searchTimerRef.current !== null) {
      clearTimeout(searchTimerRef.current)
      searchTimerRef.current = null
    }
    setTemplateKeyword('')
    void fetchTemplatePage(1)
  }, [fetchTemplatePage, setTemplateKeyword])

  const handleSwitchTenant = useCallback(
    async (targetTenantId: string) => {
      if (!targetTenantId || targetTenantId === statusRef.current.tenantId) return
      setSwitchingTenant(true)
      setInlineFeedback(null)
      try {
        const next = await platformSwitchTenant(targetTenantId)
        remoteReqSeqRef.current += 1
        clearTenantScopedData()
        setTemplateKeyword('')
        applyStatusToParent(next)
        await refreshRemoteData(next, false)
      } catch (error) {
        setInlineFeedback({ kind: 'error', text: String(error) })
      } finally {
        setSwitchingTenant(false)
      }
    },
    [
      applyStatusToParent,
      clearTenantScopedData,
      refreshRemoteData,
      setInlineFeedback,
      setTemplateKeyword,
      statusRef,
    ],
  )

  useEffect(
    () => () => {
      if (searchTimerRef.current !== null) {
        clearTimeout(searchTimerRef.current)
        searchTimerRef.current = null
      }
      remoteReqSeqRef.current += 1
    },
    [],
  )

  return {
    tenants,
    setTenants,
    switchingTenant,
    templates,
    templatesRef,
    templateTotal,
    templatePageNo,
    setTemplatePageNo,
    templateHasMore,
    templateKeyword,
    setTemplateKeyword,
    targets,
    channels,
    loadingRemote,
    channelCode,
    channelCodeRef,
    setChannelCode,
    resumeFileId,
    resumeFileIdRef,
    setResumeFileId,
    confirmArrival,
    confirmArrivalRef,
    setConfirmArrival,
    errorFileId,
    errorFileIdRef,
    setErrorFileId,
    invalidateRemoteRequests,
    clearTenantScopedData,
    refreshRemoteData,
    fetchTemplatePage,
    handleTemplateKeywordChange,
    clearTemplateSearch,
    handleSwitchTenant,
  }
}
