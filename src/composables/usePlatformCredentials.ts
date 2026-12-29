import { ref, watch } from 'vue'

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

/** 格式化平台用户显示名：tenantId 为空时仅展示用户名，禁止拼出 admin@null */
export function formatPlatformUserLabel(
  status: Pick<PlatformSessionStatus, 'username' | 'tenantId'>,
  separator = '@',
): string {
  const user = status.username?.trim() ?? ''
  if (!user) return ''
  const tenant = status.tenantId?.trim() ?? ''
  return tenant ? `${user}${separator}${tenant}` : user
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

export function usePlatformCredentials() {
  const baseUrl = ref(loadStorage(URL_STORAGE_KEY, 'http://localhost:18080'))
  const username = ref(loadStorage(USER_STORAGE_KEY, ''))
  const password = ref('')
  const rememberPassword = ref(loadStorage(REMEMBER_STORAGE_KEY, 'true') !== 'false')
  const hasSavedPassword = ref(false)

  const mfaChallengeId = ref<string | null>(null)
  const mfaUsername = ref<string | null>(null)
  const mfaCode = ref('')
  const trustDevice = ref(true)
  const pendingMfaTarget = ref<{ url: string; user: string } | null>(null)
  const pendingMfaCredential = ref('')
  let hydrateSeq = 0
  let authEpoch = 0

  function persistRememberChoice() {
    if (rememberPassword.value) {
      saveStorage(REMEMBER_STORAGE_KEY, 'true')
    } else {
      saveStorage(REMEMBER_STORAGE_KEY, 'false')
    }
  }

  function resetMfaState() {
    mfaChallengeId.value = null
    mfaUsername.value = null
    mfaCode.value = ''
    pendingMfaTarget.value = null
    pendingMfaCredential.value = ''
  }

  // 平台地址或账号发生变更时，立即同步清除旧密码、已保存标记与 MFA 临时态，并使在途异步回填与登录/MFA 请求全部失效
  watch(
    () => [baseUrl.value.trim(), username.value.trim()] as const,
    ([nextUrl, nextUser], [prevUrl, prevUser]) => {
      if (nextUrl === prevUrl && nextUser === prevUser) return
      hydrateSeq += 1
      authEpoch += 1
      password.value = ''
      hasSavedPassword.value = false
      resetMfaState()
    },
    { flush: 'sync' },
  )

  // 取消勾选“记住密码”时立即同步作废在途钥匙串回填请求，防止旧异步结果反手写回输入框
  watch(
    rememberPassword,
    (enabled) => {
      if (!enabled) {
        hydrateSeq += 1
        hasSavedPassword.value = false
      }
    },
    { flush: 'sync' },
  )

  async function cancelMfa() {
    authEpoch += 1
    resetMfaState()
    await platformCancelMfa()
  }

  async function hydrateSavedPassword() {
    const reqSeq = ++hydrateSeq
    const reqUrl = baseUrl.value.trim()
    const reqUser = username.value.trim()
    if (!rememberPassword.value || !reqUrl || !reqUser) {
      password.value = ''
      hasSavedPassword.value = false
      return
    }
    const saved = await platformLoadSavedPassword(reqUrl, reqUser)
    // 忽略过期/乱序响应：仅当序号、记住密码开关与当前地址/账号完全一致时才回填
    if (
      reqSeq !== hydrateSeq ||
      !rememberPassword.value ||
      baseUrl.value.trim() !== reqUrl ||
      username.value.trim() !== reqUser
    ) {
      return
    }
    if (saved) {
      password.value = saved
      hasSavedPassword.value = true
    } else {
      password.value = ''
      hasSavedPassword.value = false
    }
  }

  async function persistAfterLogin(url: string, user: string, pwd: string) {
    saveStorage(URL_STORAGE_KEY, url)
    saveStorage(USER_STORAGE_KEY, user)
    persistRememberChoice()
    if (rememberPassword.value) {
      try {
        await platformSavePassword(url, user, pwd)
        hasSavedPassword.value = true
      } catch {
        // 钥匙串受限时不影响登录成功
      }
    } else {
      await platformDeleteSavedPassword(url, user)
      hasSavedPassword.value = false
    }
  }

  async function clearSavedPassword() {
    await platformDeleteSavedPassword(baseUrl.value.trim(), username.value.trim())
    password.value = ''
    hasSavedPassword.value = false
  }

  async function submitCredentials(): Promise<LoginOutcome | null> {
    const url = baseUrl.value.trim()
    const user = username.value.trim()
    const pwd = password.value
    if (!url || !user || !pwd) {
      throw new Error('请完整填写平台地址、账号与密码')
    }
    const reqEpoch = ++authEpoch
    const res: PlatformLoginResult = await platformLogin(url, user, pwd)
    // 登录期间若用户已切换平台地址或账号，直接丢弃过期响应，禁止污染 MFA 或会话状态
    if (reqEpoch !== authEpoch || baseUrl.value.trim() !== url || username.value.trim() !== user) {
      return null
    }
    if (res.authStatus === 'MFA_REQUIRED' && res.challengeId) {
      mfaChallengeId.value = res.challengeId
      mfaUsername.value = res.username || user
      mfaCode.value = ''
      pendingMfaTarget.value = { url, user }
      pendingMfaCredential.value = pwd
      return null
    }
    if (!res.session) {
      throw new Error('平台未返回有效会话，请重试')
    }
    await persistAfterLogin(url, user, pwd)
    password.value = ''
    resetMfaState()
    return { session: res.session, mustChangePassword: res.mustChangePassword }
  }

  async function submitMfa(): Promise<LoginOutcome | null> {
    const challengeId = mfaChallengeId.value
    if (!challengeId) {
      throw new Error('二步验证会话已失效，请重新登录')
    }
    const code = mfaCode.value.trim()
    if (code.length < 6 || code.length > 32) {
      throw new Error('请输入 6 位动态验证码或一次性恢复码')
    }
    const reqEpoch = ++authEpoch
    const res = await platformVerifyMfa(challengeId, code, trustDevice.value)
    if (reqEpoch !== authEpoch || mfaChallengeId.value !== challengeId) {
      return null
    }
    if (!res.session) {
      throw new Error('二步验证通过但未获取到会话信息，请重试')
    }
    if (pendingMfaTarget.value) {
      const { url, user } = pendingMfaTarget.value
      const pwd = pendingMfaCredential.value
      await persistAfterLogin(url, user, pwd)
    }
    password.value = ''
    resetMfaState()
    return { session: res.session, mustChangePassword: res.mustChangePassword }
  }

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
    persistRememberChoice,
    resetMfaState,
    cancelMfa,
    hydrateSavedPassword,
    clearSavedPassword,
    submitCredentials,
    submitMfa,
  }
}
