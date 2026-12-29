import { nextTick } from 'vue'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mockLoadPassword = vi.fn()
const mockSavePassword = vi.fn()
const mockDeletePassword = vi.fn()
const mockCancelMfa = vi.fn()
const mockVerifyMfa = vi.fn()
const mockPlatformLogin = vi.fn()

vi.mock('@/lib/ipc', () => ({
  platformLogin: (...args: unknown[]) => mockPlatformLogin(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  platformLoadSavedPassword: (...args: unknown[]) => mockLoadPassword(...args),
  platformSavePassword: (...args: unknown[]) => mockSavePassword(...args),
  platformDeleteSavedPassword: (...args: unknown[]) => mockDeletePassword(...args),
  platformCancelMfa: (...args: unknown[]) => mockCancelMfa(...args),
  platformVerifyMfa: (...args: unknown[]) => mockVerifyMfa(...args),
}))

import { formatPlatformUserLabel, usePlatformCredentials } from './usePlatformCredentials'

describe('usePlatformCredentials (Q17)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    vi.clearAllMocks()
  })

  it('切换平台地址或账号时立即清空旧密码与 MFA 状态，无保存密码时绝不残留旧值', async () => {
    mockLoadPassword.mockImplementation(async (url: string, user: string) => {
      if (url === 'http://platform-a:18080' && user === 'admin') return 'SECRET_A'
      return null
    })

    const creds = usePlatformCredentials()
    creds.baseUrl.value = 'http://platform-a:18080'
    creds.username.value = 'admin'
    await nextTick()

    await creds.hydrateSavedPassword()
    expect(creds.password.value).toBe('SECRET_A')
    expect(creds.hasSavedPassword.value).toBe(true)

    // 模拟已进入 MFA 状态
    creds.mfaChallengeId.value = 'chal-1'
    creds.mfaCode.value = '123456'

    // 切换到无保存密码的新平台地址：旧密码与 MFA 状态必须立刻清空
    creds.baseUrl.value = 'http://platform-b:18080'
    await nextTick()
    expect(creds.password.value).toBe('')
    expect(creds.hasSavedPassword.value).toBe(false)
    expect(creds.mfaChallengeId.value).toBeNull()
    expect(creds.mfaCode.value).toBe('')

    // 对新地址再次回填（未查到密码）：仍保持空字符串
    await creds.hydrateSavedPassword()
    expect(creds.password.value).toBe('')
    expect(creds.hasSavedPassword.value).toBe(false)
  })

  it('忽略乱序返回的旧地址异步钥匙串查询响应', async () => {
    let resolveSlowA!: (v: string | null) => void
    const slowPromiseA = new Promise<string | null>((resolve) => {
      resolveSlowA = resolve
    })
    mockLoadPassword.mockImplementation((url: string) => {
      if (url === 'http://platform-a:18080') return slowPromiseA
      return Promise.resolve('SECRET_B')
    })

    const creds = usePlatformCredentials()
    creds.baseUrl.value = 'http://platform-a:18080'
    creds.username.value = 'admin'
    await nextTick()

    // 发起 A 的慢查询
    const pA = creds.hydrateSavedPassword()

    // A 尚未返回时切换到 B 并完成 B 的查询
    creds.baseUrl.value = 'http://platform-b:18080'
    await nextTick()
    await creds.hydrateSavedPassword()
    expect(creds.password.value).toBe('SECRET_B')
    expect(creds.hasSavedPassword.value).toBe(true)

    // 此时 A 的过期查询才返回：必须被忽略，绝不能覆盖 B 的密码
    resolveSlowA('STALE_SECRET_A')
    await pA
    expect(creds.password.value).toBe('SECRET_B')
    expect(creds.hasSavedPassword.value).toBe(true)
  })

  it('查询保存密码期间取消勾选记住密码时，过期响应不会回填密码', async () => {
    let resolveLoad!: (v: string | null) => void
    mockLoadPassword.mockReturnValue(
      new Promise<string | null>((resolve) => {
        resolveLoad = resolve
      }),
    )

    const creds = usePlatformCredentials()
    creds.baseUrl.value = 'http://platform-a:18080'
    creds.username.value = 'admin'
    creds.rememberPassword.value = true
    await nextTick()

    const pending = creds.hydrateSavedPassword()
    // 查询尚未返回时用户取消勾选“记住密码”
    creds.rememberPassword.value = false
    await nextTick()

    resolveLoad('SAVED_SECRET')
    await pending
    expect(creds.password.value).toBe('')
    expect(creds.hasSavedPassword.value).toBe(false)
  })

  it('登录请求尚未返回时切换平台地址，旧登录的 MFA 响应必须被丢弃', async () => {
    let resolveLogin!: (v: unknown) => void
    mockPlatformLogin.mockReturnValue(
      new Promise((resolve) => {
        resolveLogin = resolve
      }),
    )

    const creds = usePlatformCredentials()
    creds.baseUrl.value = 'http://platform-a:18080'
    creds.username.value = 'admin'
    await nextTick()
    creds.password.value = 'pwd-a'

    const loginPromise = creds.submitCredentials()
    // 登录请求在途时切换平台地址
    creds.baseUrl.value = 'http://platform-b:18080'
    await nextTick()

    resolveLogin({
      authStatus: 'MFA_REQUIRED',
      challengeId: 'stale-chal-a',
      username: 'admin',
      mustChangePassword: false,
      session: null,
    })
    const outcome = await loginPromise
    expect(outcome).toBeNull()
    expect(creds.mfaChallengeId.value).toBeNull()
    expect(creds.mfaUsername.value).toBeNull()
  })

  it('formatPlatformUserLabel 在 tenantId 为空时仅显示用户名，不拼出 admin@null', () => {
    expect(formatPlatformUserLabel({ username: 'admin', tenantId: null })).toBe('admin')
    expect(formatPlatformUserLabel({ username: 'admin', tenantId: '' })).toBe('admin')
    expect(formatPlatformUserLabel({ username: 'admin', tenantId: '   ' })).toBe('admin')
    expect(formatPlatformUserLabel({ username: 'admin', tenantId: 'ta' })).toBe('admin@ta')
    expect(formatPlatformUserLabel({ username: 'admin', tenantId: 'ta' }, ' @ ')).toBe('admin @ ta')
    expect(formatPlatformUserLabel({ username: null, tenantId: 'ta' })).toBe('')
  })
})
