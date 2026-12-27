import { ref } from 'vue'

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
  const pendingSecrets = ref<{ url: string; user: string; pwd: string } | null>(null)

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
    pendingSecrets.value = null
  }

  async function cancelMfa() {
    resetMfaState()
    await platformCancelMfa()
  }

  async function hydrateSavedPassword() {
    if (!rememberPassword.value || !baseUrl.value.trim() || !username.value.trim()) {
      hasSavedPassword.value = false
      return
    }
    const saved = await platformLoadSavedPassword(baseUrl.value.trim(), username.value.trim())
    if (saved) {
      password.value = saved
      hasSavedPassword.value = true
    } else {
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
    const res: PlatformLoginResult = await platformLogin(url, user, pwd)
    if (res.authStatus === 'MFA_REQUIRED' && res.challengeId) {
      mfaChallengeId.value = res.challengeId
      mfaUsername.value = res.username || user
      mfaCode.value = ''
      pendingSecrets.value = { url, user, pwd }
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

  async function submitMfa(): Promise<LoginOutcome> {
    if (!mfaChallengeId.value) {
      throw new Error('二步验证会话已失效，请重新登录')
    }
    const code = mfaCode.value.trim()
    if (code.length < 6 || code.length > 32) {
      throw new Error('请输入 6 位动态验证码或一次性恢复码')
    }
    const res = await platformVerifyMfa(mfaChallengeId.value, code, trustDevice.value)
    if (!res.session) {
      throw new Error('二步验证通过但未获取到会话信息，请重试')
    }
    if (pendingSecrets.value) {
      const { url, user, pwd } = pendingSecrets.value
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
