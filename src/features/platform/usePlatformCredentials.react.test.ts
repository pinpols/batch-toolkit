import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  loadPassword: vi.fn(),
  savePassword: vi.fn(),
  deletePassword: vi.fn(),
  cancelMfa: vi.fn(),
  verifyMfa: vi.fn(),
  platformLogin: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  platformLogin: (...args: unknown[]) => mocks.platformLogin(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  platformLoadSavedPassword: (...args: unknown[]) => mocks.loadPassword(...args),
  platformSavePassword: (...args: unknown[]) => mocks.savePassword(...args),
  platformDeleteSavedPassword: (...args: unknown[]) => mocks.deletePassword(...args),
  platformCancelMfa: (...args: unknown[]) => mocks.cancelMfa(...args),
  platformVerifyMfa: (...args: unknown[]) => mocks.verifyMfa(...args),
}))

import {
  usePlatformCredentials,
  type LoginOutcome,
} from '@/features/platform/usePlatformCredentials'
import type { PlatformSessionStatus } from '@/types/toolkit'

function sessionFixture(tenantId = 'ta'): PlatformSessionStatus {
  return {
    connected: true,
    baseUrl: 'http://platform-a:18080',
    username: 'admin',
    tenantId,
    authorities: ['ROLE_ADMIN'],
  }
}

describe('usePlatformCredentials (React / Q17)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('clears old password and MFA state when switching platform address or account', async () => {
    mocks.loadPassword.mockImplementation(async (url: string, user: string) => {
      if (url === 'http://platform-a:18080' && user === 'admin') return 'SECRET_A'
      return null
    })

    const { result } = renderHook(() => usePlatformCredentials())
    act(() => {
      result.current.setBaseUrl('http://platform-a:18080')
      result.current.setUsername('admin')
    })

    await act(async () => {
      await result.current.hydrateSavedPassword()
    })
    expect(result.current.password).toBe('SECRET_A')
    expect(result.current.hasSavedPassword).toBe(true)

    act(() => {
      result.current.setMfaChallengeId('chal-1')
      result.current.setMfaCode('123456')
    })

    act(() => {
      result.current.setBaseUrl('http://platform-b:18080')
    })
    expect(result.current.password).toBe('')
    expect(result.current.hasSavedPassword).toBe(false)
    expect(result.current.mfaChallengeId).toBeNull()
    expect(result.current.mfaCode).toBe('')

    await act(async () => {
      await result.current.hydrateSavedPassword()
    })
    expect(result.current.password).toBe('')
    expect(result.current.hasSavedPassword).toBe(false)
  })

  it('ignores stale async keychain response from the previous address', async () => {
    let resolveSlowA!: (value: string | null) => void
    const slowPromiseA = new Promise<string | null>((resolve) => {
      resolveSlowA = resolve
    })
    mocks.loadPassword.mockImplementation((url: string) => {
      if (url === 'http://platform-a:18080') return slowPromiseA
      return Promise.resolve('SECRET_B')
    })

    const { result } = renderHook(() => usePlatformCredentials())
    act(() => {
      result.current.setBaseUrl('http://platform-a:18080')
      result.current.setUsername('admin')
    })

    let pendingA!: Promise<void>
    act(() => {
      pendingA = result.current.hydrateSavedPassword()
    })

    act(() => {
      result.current.setBaseUrl('http://platform-b:18080')
    })
    await act(async () => {
      await result.current.hydrateSavedPassword()
    })
    expect(result.current.password).toBe('SECRET_B')
    expect(result.current.hasSavedPassword).toBe(true)

    await act(async () => {
      resolveSlowA('STALE_SECRET_A')
      await pendingA
    })
    expect(result.current.password).toBe('SECRET_B')
    expect(result.current.hasSavedPassword).toBe(true)
  })

  it('does not backfill password when remember-password is unchecked during load', async () => {
    let resolveLoad!: (value: string | null) => void
    mocks.loadPassword.mockReturnValue(
      new Promise<string | null>((resolve) => {
        resolveLoad = resolve
      }),
    )

    const { result } = renderHook(() => usePlatformCredentials())
    act(() => {
      result.current.setBaseUrl('http://platform-a:18080')
      result.current.setUsername('admin')
      result.current.setRememberPassword(true)
    })

    let pending!: Promise<void>
    act(() => {
      pending = result.current.hydrateSavedPassword()
    })
    act(() => {
      result.current.setRememberPassword(false)
    })

    await act(async () => {
      resolveLoad('SAVED_SECRET')
      await pending
    })
    expect(result.current.password).toBe('')
    expect(result.current.hasSavedPassword).toBe(false)
  })

  it('discards stale MFA login response when platform address changes in flight', async () => {
    let resolveLogin!: (value: unknown) => void
    mocks.platformLogin.mockReturnValue(
      new Promise((resolve) => {
        resolveLogin = resolve
      }),
    )

    const { result } = renderHook(() => usePlatformCredentials())
    act(() => {
      result.current.setBaseUrl('http://platform-a:18080')
      result.current.setUsername('admin')
      result.current.setPassword('pwd-a')
    })

    let loginPromise!: ReturnType<typeof result.current.submitCredentials>
    act(() => {
      loginPromise = result.current.submitCredentials()
    })
    act(() => {
      result.current.setBaseUrl('http://platform-b:18080')
    })

    let outcome: LoginOutcome | null | undefined
    await act(async () => {
      resolveLogin({
        authStatus: 'MFA_REQUIRED',
        challengeId: 'stale-chal-a',
        username: 'admin',
        mustChangePassword: false,
        session: null,
      })
      outcome = await loginPromise
    })
    expect(outcome).toBeNull()
    expect(result.current.mfaChallengeId).toBeNull()
    expect(result.current.mfaUsername).toBeNull()
  })

  it('saves password on non-MFA login and clears saved credential explicitly', async () => {
    mocks.platformLogin.mockResolvedValue({
      authStatus: 'LOGIN_SUCCESS',
      session: sessionFixture('ta'),
      challengeId: null,
      username: 'admin',
      tenantId: 'ta',
      mustChangePassword: false,
    })
    mocks.savePassword.mockResolvedValue(undefined)
    mocks.deletePassword.mockResolvedValue(undefined)

    const { result } = renderHook(() => usePlatformCredentials())
    act(() => {
      result.current.setBaseUrl('http://platform-a:18080')
      result.current.setUsername('admin')
      result.current.setPassword('secret')
      result.current.setRememberPassword(true)
    })

    const outcome = (await act(async () =>
      result.current.submitCredentials(),
    )) as LoginOutcome | null
    expect(outcome?.session.tenantId).toBe('ta')
    expect(mocks.savePassword).toHaveBeenCalledWith('http://platform-a:18080', 'admin', 'secret')
    expect(result.current.password).toBe('')
    expect(result.current.hasSavedPassword).toBe(true)
    expect(window.localStorage.getItem('ottok.platformBaseUrl')).toBe('http://platform-a:18080')
    expect(window.localStorage.getItem('ottok.platformUsername')).toBe('admin')
    expect(window.localStorage.getItem('ottok.platformRememberPassword')).toBe('true')
    expect(window.localStorage.getItem('ottok.platformPassword')).toBeNull()

    await act(async () => {
      await result.current.clearSavedPassword()
    })
    expect(mocks.deletePassword).toHaveBeenCalledWith('http://platform-a:18080', 'admin')
    expect(result.current.hasSavedPassword).toBe(false)
    expect(result.current.password).toBe('')
  })
})
