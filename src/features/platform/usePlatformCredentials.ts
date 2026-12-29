import { useCallback, useEffect, useRef, useState } from 'react'

import { platformLogin } from '@/lib/ipc'
import {
  platformCancelMfa,
  platformDeleteSavedPassword,
  platformLoadSavedPassword,
  platformSavePassword,
  platformVerifyMfa,
} from '@/lib/ipcOps'
import type { PlatformLoginResult, PlatformSessionStatus } from '@/types/toolkit'

const URL_STORAGE_KEY = 'ottok.platformBaseUrl'
const USER_STORAGE_KEY = 'ottok.platformUsername'
const REMEMBER_STORAGE_KEY = 'ottok.platformRememberPassword'

function loadStorage(key: string, fallback: string): string {
  try {
    return window.localStorage.getItem(key) || fallback
  } catch {
    return fallback
  }
}

function saveStorage(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value)
  } catch {
    // 忽略受限环境存储异常
  }
}

export interface LoginOutcome {
  session: PlatformSessionStatus
  mustChangePassword: boolean
}

export interface PlatformRoleAccess {
  isSystemTenant: boolean
  canSwitchTenant: boolean
  canViewTemplates: boolean
  canUpload: boolean
  visibleTabs: Array<{ id: 'templates' | 'upload' | 'errors'; label: string }>
  roleHint: string
}

export function resolvePlatformRoleAccess(
  status: PlatformSessionStatus,
  tenantCount: number,
): PlatformRoleAccess {
  const authorities = new Set(status.authorities ?? [])
  const isSystemTenant = !status.tenantId || status.tenantId === 'system'
  const isAdmin = authorities.has('ROLE_ADMIN')
  const isAuditor = authorities.has('ROLE_AUDITOR')
  const isTenantAdmin = authorities.has('ROLE_TENANT_ADMIN')
  const isTenantUser = authorities.has('ROLE_TENANT_USER')

  const canSwitchTenant = isAdmin || isAuditor
  const canViewTemplates = isAdmin || isTenantAdmin || isAuditor
  const canUpload = (isTenantAdmin || isAdmin) && !isSystemTenant

  const visibleTabs: Array<{ id: 'templates' | 'upload' | 'errors'; label: string }> = []
  if (canViewTemplates) visibleTabs.push({ id: 'templates', label: '模板契约' })
  if (canUpload) visibleTabs.push({ id: 'upload', label: '分片直投' })
  visibleTabs.push({ id: 'errors', label: '错误排障' })

  let roleHint = ''
  if (status.connected) {
    if (isAdmin && isSystemTenant) {
      roleHint =
        tenantCount > 0
          ? '当前位于 system 作用域，请从上方切换目标业务租户以查看模板或执行分片直投。'
          : '当前为平台超管（system）且尚未检测到可用业务租户，请先在 OtterFlow 控制台创建租户。'
    } else if (isAuditor) {
      roleHint = '当前为平台只读审计账号，可切换租户查看模板契约与拉取错误行，不支持分片上传。'
    } else if (isTenantUser && !isTenantAdmin) {
      roleHint =
        '当前为租户只读账号，仅支持按 fileId 拉取错误行排障；如需直投上传或导出模板，请使用租户管理员账号。'
    }
  }
  return { isSystemTenant, canSwitchTenant, canViewTemplates, canUpload, visibleTabs, roleHint }
}

/**
 * 平台登录凭据与 MFA 状态：保留既有偏好键，密码/验证码/可信设备令牌只驻留组件内存。
 * 切换平台地址或账号、取消记住密码、取消 MFA 时通过序号/纪元丢弃在途过期响应。
 */
export function usePlatformCredentials() {
  const [baseUrl, setBaseUrlState] = useState(() =>
    loadStorage(URL_STORAGE_KEY, 'http://localhost:18080'),
  )
  const [username, setUsernameState] = useState(() => loadStorage(USER_STORAGE_KEY, ''))
  const [password, setPasswordState] = useState('')
  const [rememberPassword, setRememberPasswordState] = useState(
    () => loadStorage(REMEMBER_STORAGE_KEY, 'true') !== 'false',
  )
  const [hasSavedPassword, setHasSavedPasswordState] = useState(false)
  const [mfaChallengeId, setMfaChallengeIdState] = useState<string | null>(null)
  const [mfaUsername, setMfaUsernameState] = useState<string | null>(null)
  const [mfaCode, setMfaCodeState] = useState('')
  const [trustDevice, setTrustDeviceState] = useState(true)

  const baseUrlRef = useRef(baseUrl)
  const usernameRef = useRef(username)
  const passwordRef = useRef('')
  const rememberPasswordRef = useRef(rememberPassword)
  const hasSavedPasswordRef = useRef(false)
  const mfaChallengeIdRef = useRef<string | null>(null)
  const mfaUsernameRef = useRef<string | null>(null)
  const mfaCodeRef = useRef('')
  const trustDeviceRef = useRef(true)
  const pendingMfaTargetRef = useRef<{ url: string; user: string } | null>(null)
  const pendingMfaCredentialRef = useRef('')
  const hydrateSeqRef = useRef(0)
  const authEpochRef = useRef(0)

  const setPasswordRaw = useCallback((value: string) => {
    passwordRef.current = value
    setPasswordState(value)
  }, [])

  const setHasSavedRaw = useCallback((value: boolean) => {
    hasSavedPasswordRef.current = value
    setHasSavedPasswordState(value)
  }, [])

  const resetMfaState = useCallback(() => {
    mfaChallengeIdRef.current = null
    setMfaChallengeIdState(null)
    mfaUsernameRef.current = null
    setMfaUsernameState(null)
    mfaCodeRef.current = ''
    setMfaCodeState('')
    pendingMfaTargetRef.current = null
    pendingMfaCredentialRef.current = ''
  }, [])

  const setBaseUrl = useCallback(
    (next: string) => {
      const nextUrl = next.trim()
      const prevUrl = baseUrlRef.current.trim()
      baseUrlRef.current = next
      setBaseUrlState(next)
      if (nextUrl === prevUrl) return
      // 平台地址变更时立即清除旧密码、已保存标记与 MFA 临时态，并作废在途回填与登录请求
      hydrateSeqRef.current += 1
      authEpochRef.current += 1
      setPasswordRaw('')
      setHasSavedRaw(false)
      resetMfaState()
    },
    [resetMfaState, setHasSavedRaw, setPasswordRaw],
  )

  const setUsername = useCallback(
    (next: string) => {
      const nextUser = next.trim()
      const prevUser = usernameRef.current.trim()
      usernameRef.current = next
      setUsernameState(next)
      if (nextUser === prevUser) return
      hydrateSeqRef.current += 1
      authEpochRef.current += 1
      setPasswordRaw('')
      setHasSavedRaw(false)
      resetMfaState()
    },
    [resetMfaState, setHasSavedRaw, setPasswordRaw],
  )

  const setPassword = setPasswordRaw

  const setRememberPassword = useCallback(
    (next: boolean) => {
      const prev = rememberPasswordRef.current
      rememberPasswordRef.current = next
      setRememberPasswordState(next)
      if (next === prev) return
      if (!next) {
        // 取消勾选“记住密码”时立即作废在途钥匙串回填请求，防止旧异步结果反写输入框
        hydrateSeqRef.current += 1
        setHasSavedRaw(false)
      }
    },
    [setHasSavedRaw],
  )

  const setMfaChallengeId = useCallback((value: string | null) => {
    mfaChallengeIdRef.current = value
    setMfaChallengeIdState(value)
  }, [])

  const setMfaUsername = useCallback((value: string | null) => {
    mfaUsernameRef.current = value
    setMfaUsernameState(value)
  }, [])

  const setMfaCode = useCallback((value: string) => {
    mfaCodeRef.current = value
    setMfaCodeState(value)
  }, [])

  const setTrustDevice = useCallback((value: boolean) => {
    trustDeviceRef.current = value
    setTrustDeviceState(value)
  }, [])

  const persistRememberChoice = useCallback(() => {
    saveStorage(REMEMBER_STORAGE_KEY, rememberPasswordRef.current ? 'true' : 'false')
  }, [])

  useEffect(
    () => () => {
      // 卸载后使所有在途异步响应失效
      hydrateSeqRef.current += 1
      authEpochRef.current += 1
    },
    [],
  )

  const cancelMfa = useCallback(async () => {
    authEpochRef.current += 1
    resetMfaState()
    await platformCancelMfa()
  }, [resetMfaState])

  const hydrateSavedPassword = useCallback(async () => {
    const reqSeq = ++hydrateSeqRef.current
    const reqUrl = baseUrlRef.current.trim()
    const reqUser = usernameRef.current.trim()
    if (!rememberPasswordRef.current || !reqUrl || !reqUser) {
      setPasswordRaw('')
      setHasSavedRaw(false)
      return
    }
    let saved: string | null
    try {
      saved = await platformLoadSavedPassword(reqUrl, reqUser)
    } catch {
      saved = null
    }
    // 忽略过期/乱序响应：仅当序号、记住密码开关与当前地址/账号完全一致时才回填
    if (
      reqSeq !== hydrateSeqRef.current ||
      !rememberPasswordRef.current ||
      baseUrlRef.current.trim() !== reqUrl ||
      usernameRef.current.trim() !== reqUser
    ) {
      return
    }
    if (saved) {
      setPasswordRaw(saved)
      setHasSavedRaw(true)
    } else {
      setPasswordRaw('')
      setHasSavedRaw(false)
    }
  }, [setHasSavedRaw, setPasswordRaw])

  const persistAfterLogin = useCallback(
    async (url: string, user: string, pwd: string) => {
      saveStorage(URL_STORAGE_KEY, url)
      saveStorage(USER_STORAGE_KEY, user)
      persistRememberChoice()
      if (rememberPasswordRef.current) {
        try {
          await platformSavePassword(url, user, pwd)
          setHasSavedRaw(true)
        } catch {
          // 钥匙串受限时不影响登录成功
        }
      } else {
        await platformDeleteSavedPassword(url, user)
        setHasSavedRaw(false)
      }
    },
    [persistRememberChoice, setHasSavedRaw],
  )

  const clearSavedPassword = useCallback(async () => {
    await platformDeleteSavedPassword(baseUrlRef.current.trim(), usernameRef.current.trim())
    setPasswordRaw('')
    setHasSavedRaw(false)
  }, [setHasSavedRaw, setPasswordRaw])

  const submitCredentials = useCallback(async (): Promise<LoginOutcome | null> => {
    const url = baseUrlRef.current.trim()
    const user = usernameRef.current.trim()
    const pwd = passwordRef.current
    if (!url || !user || !pwd) {
      throw new Error('请完整填写平台地址、账号与密码')
    }
    const reqEpoch = ++authEpochRef.current
    const res: PlatformLoginResult = await platformLogin(url, user, pwd)
    // 登录期间若用户已切换平台地址或账号，直接丢弃过期响应，禁止污染 MFA 或会话状态
    if (
      reqEpoch !== authEpochRef.current ||
      baseUrlRef.current.trim() !== url ||
      usernameRef.current.trim() !== user
    ) {
      return null
    }
    if (res.authStatus === 'MFA_REQUIRED' && res.challengeId) {
      setMfaChallengeId(res.challengeId)
      setMfaUsername(res.username || user)
      setMfaCode('')
      pendingMfaTargetRef.current = { url, user }
      pendingMfaCredentialRef.current = pwd
      return null
    }
    if (!res.session) {
      throw new Error('平台未返回有效会话，请重试')
    }
    await persistAfterLogin(url, user, pwd)
    setPasswordRaw('')
    resetMfaState()
    return { session: res.session, mustChangePassword: res.mustChangePassword }
  }, [
    persistAfterLogin,
    resetMfaState,
    setMfaChallengeId,
    setMfaCode,
    setMfaUsername,
    setPasswordRaw,
  ])

  const submitMfa = useCallback(async (): Promise<LoginOutcome | null> => {
    const challengeId = mfaChallengeIdRef.current
    if (!challengeId) {
      throw new Error('二步验证会话已失效，请重新登录')
    }
    const code = mfaCodeRef.current.trim()
    if (code.length < 6 || code.length > 32) {
      throw new Error('请输入 6 位动态验证码或一次性恢复码')
    }
    const reqEpoch = ++authEpochRef.current
    const res = await platformVerifyMfa(challengeId, code, trustDeviceRef.current)
    if (reqEpoch !== authEpochRef.current || mfaChallengeIdRef.current !== challengeId) {
      return null
    }
    if (!res.session) {
      throw new Error('二步验证通过但未获取到会话信息，请重试')
    }
    if (pendingMfaTargetRef.current) {
      const { url, user } = pendingMfaTargetRef.current
      const pwd = pendingMfaCredentialRef.current
      await persistAfterLogin(url, user, pwd)
    }
    setPasswordRaw('')
    resetMfaState()
    return { session: res.session, mustChangePassword: res.mustChangePassword }
  }, [persistAfterLogin, resetMfaState, setPasswordRaw])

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
    setMfaChallengeId,
    setMfaUsername,
    setMfaCode,
    setTrustDevice,
    persistRememberChoice,
    resetMfaState,
    cancelMfa,
    hydrateSavedPassword,
    clearSavedPassword,
    submitCredentials,
    submitMfa,
  }
}
