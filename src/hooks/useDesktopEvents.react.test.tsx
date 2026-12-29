import { StrictMode } from 'react'
import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { useDesktopEvents } from '@/hooks/useDesktopEvents'
import type { DeepLinkPayload } from '@/types/platform'

const mocks = vi.hoisted(() => ({
  listenFileDrop: vi.fn(),
  listenMenuAction: vi.fn(),
  listenDeepLink: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  listenFileDrop: (...args: unknown[]) => mocks.listenFileDrop(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  listenMenuAction: (...args: unknown[]) => mocks.listenMenuAction(...args),
  listenDeepLink: (...args: unknown[]) => mocks.listenDeepLink(...args),
}))

interface DropCall {
  onDrop: (paths: string[]) => void
  onHover: (hovering: boolean) => void
}

interface MenuCall {
  handlers: Record<string, () => void>
}

interface DeepLinkCall {
  handler: (payload: DeepLinkPayload) => void
}

const deepLinkPayload: DeepLinkPayload = {
  action: 'open',
  server: 'https://platform.example.test',
  channelCode: 'ch-1',
  fileId: 7,
  templateCode: 'tpl-1',
}

function createHandlers() {
  return {
    onDrop: vi.fn(),
    onHover: vi.fn(),
    onMenuAction: vi.fn(),
    onDeepLink: vi.fn(),
  }
}

describe('useDesktopEvents (React)', () => {
  let dropCalls: DropCall[]
  let menuCalls: MenuCall[]
  let deepLinkCalls: DeepLinkCall[]
  let unlisteners: ReturnType<typeof vi.fn>[]

  beforeEach(() => {
    dropCalls = []
    menuCalls = []
    deepLinkCalls = []
    unlisteners = []
    mocks.listenFileDrop.mockReset()
    mocks.listenMenuAction.mockReset()
    mocks.listenDeepLink.mockReset()

    mocks.listenFileDrop.mockImplementation(
      (onDrop: (paths: string[]) => void, onHover: (hovering: boolean) => void) => {
        dropCalls.push({ onDrop, onHover })
        const unlisten = vi.fn()
        unlisteners.push(unlisten)
        return Promise.resolve(unlisten)
      },
    )
    mocks.listenMenuAction.mockImplementation((handlers: Record<string, () => void>) => {
      menuCalls.push({ handlers })
      const unlisten = vi.fn()
      unlisteners.push(unlisten)
      return Promise.resolve(unlisten)
    })
    mocks.listenDeepLink.mockImplementation((handler: (payload: DeepLinkPayload) => void) => {
      deepLinkCalls.push({ handler })
      const unlisten = vi.fn()
      unlisteners.push(unlisten)
      return Promise.resolve(unlisten)
    })
  })

  it('registers root listeners once and unregisters all on unmount', async () => {
    const handlers = createHandlers()
    const { unmount } = renderHook(() => useDesktopEvents(handlers))
    await act(async () => {
      await Promise.resolve()
    })

    expect(mocks.listenFileDrop).toHaveBeenCalledTimes(1)
    expect(mocks.listenMenuAction).toHaveBeenCalledTimes(1)
    expect(mocks.listenDeepLink).toHaveBeenCalledTimes(1)
    expect(unlisteners).toHaveLength(3)

    act(() => {
      dropCalls[0].onDrop(['/data/a.csv'])
      dropCalls[0].onHover(true)
      menuCalls[0].handlers['open-settings']()
      deepLinkCalls[0].handler(deepLinkPayload)
    })
    expect(handlers.onDrop).toHaveBeenCalledWith(['/data/a.csv'])
    expect(handlers.onHover).toHaveBeenCalledWith(true)
    expect(handlers.onMenuAction).toHaveBeenCalledWith('open-settings')
    expect(handlers.onDeepLink).toHaveBeenCalledWith(deepLinkPayload)

    unmount()
    expect(unlisteners.every((fn) => fn.mock.calls.length === 1)).toBe(true)

    // 卸载后底层误触发回调被忽略
    dropCalls[0].onDrop(['/data/late.csv'])
    menuCalls[0].handlers['toggle-theme']()
    deepLinkCalls[0].handler(deepLinkPayload)
    expect(handlers.onDrop).toHaveBeenCalledTimes(1)
    expect(handlers.onMenuAction).toHaveBeenCalledTimes(1)
    expect(handlers.onDeepLink).toHaveBeenCalledTimes(1)
  })

  it('cleans up first StrictMode registration and keeps remounted listeners single-active', async () => {
    const handlers = createHandlers()
    const { unmount } = renderHook(() => useDesktopEvents(handlers), {
      wrapper: StrictMode,
    })
    await act(async () => {
      await Promise.resolve()
    })

    // StrictMode 下 setup -> cleanup -> setup，旧监听已注销，仅新监听生效
    expect(mocks.listenFileDrop).toHaveBeenCalledTimes(2)
    expect(unlisteners).toHaveLength(6)
    expect(unlisteners.slice(0, 3).every((fn) => fn.mock.calls.length === 1)).toBe(true)
    expect(unlisteners.slice(3).every((fn) => fn.mock.calls.length === 0)).toBe(true)

    dropCalls[1].onDrop(['/data/new.csv'])
    expect(handlers.onDrop).toHaveBeenCalledTimes(1)
    expect(handlers.onDrop).toHaveBeenCalledWith(['/data/new.csv'])

    unmount()
    expect(unlisteners.slice(3).every((fn) => fn.mock.calls.length === 1)).toBe(true)
  })

  it('unregisters a pending listener as soon as its registration resolves after unmount', async () => {
    let resolveDrop: ((unlisten: () => void) => void) | null = null
    const pendingDropCalls: DropCall[] = []
    const unlistenDrop = vi.fn()
    mocks.listenFileDrop.mockImplementationOnce(
      (onDrop: (paths: string[]) => void, onHover: (hovering: boolean) => void) => {
        pendingDropCalls.push({ onDrop, onHover })
        return new Promise<() => void>((resolve) => {
          resolveDrop = resolve
        })
      },
    )

    const handlers = createHandlers()
    const { unmount } = renderHook(() => useDesktopEvents(handlers))
    unmount()

    await act(async () => {
      resolveDrop?.(unlistenDrop)
      await Promise.resolve()
    })

    expect(unlistenDrop).toHaveBeenCalledTimes(1)
    pendingDropCalls[0]?.onDrop(['/data/late.csv'])
    expect(handlers.onDrop).not.toHaveBeenCalled()
  })

  it('silently ignores failed registrations and synchronous throws', async () => {
    mocks.listenFileDrop.mockImplementationOnce(() => {
      throw new Error('sync failure')
    })
    mocks.listenMenuAction.mockImplementationOnce(() =>
      Promise.reject(new Error('register failed')),
    )
    mocks.listenDeepLink.mockImplementationOnce((handler: (payload: DeepLinkPayload) => void) => {
      deepLinkCalls.push({ handler })
      return Promise.resolve(vi.fn())
    })

    const handlers = createHandlers()
    const { unmount } = renderHook(() => useDesktopEvents(handlers))
    await act(async () => {
      await Promise.resolve()
      await Promise.resolve()
    })

    expect(dropCalls).toHaveLength(0)
    expect(menuCalls).toHaveLength(0)
    expect(deepLinkCalls).toHaveLength(1)
    unmount()
  })
})
