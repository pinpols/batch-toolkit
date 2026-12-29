import { act, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { cycleThemeMode, initTheme, resolveIsDark, setThemeMode, useTheme } from '@/hooks/useTheme'

function createMatchMedia(initialMatches: boolean) {
  let matches = initialMatches
  const listeners = new Set<(event: MediaQueryListEvent) => void>()
  const mediaQuery = {
    get matches() {
      return matches
    },
    media: '(prefers-color-scheme: dark)',
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: (_type: string, listener: (event: MediaQueryListEvent) => void) => {
      listeners.add(listener)
    },
    removeEventListener: (_type: string, listener: (event: MediaQueryListEvent) => void) => {
      listeners.delete(listener)
    },
    dispatchEvent: vi.fn(),
    toggle(next: boolean) {
      matches = next
      const event = { matches } as MediaQueryListEvent
      for (const listener of [...listeners]) listener(event)
    },
    listenerCount: () => listeners.size,
  }
  return mediaQuery
}

describe('useTheme (React)', () => {
  const originalMatchMedia = window.matchMedia

  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.style.colorScheme = ''
  })

  afterEach(() => {
    window.matchMedia = originalMatchMedia
    vi.restoreAllMocks()
  })

  it('resolves dark state across system, light and dark modes', () => {
    expect(resolveIsDark('dark', false)).toBe(true)
    expect(resolveIsDark('light', true)).toBe(false)
    expect(resolveIsDark('system', true)).toBe(true)
    expect(resolveIsDark('system', false)).toBe(false)
  })

  it('persists theme mode and updates root class and colorScheme', () => {
    const media = createMatchMedia(false)
    window.matchMedia = vi.fn().mockReturnValue(media) as unknown as typeof window.matchMedia

    initTheme()
    setThemeMode('dark')
    expect(document.documentElement.classList.contains('dark')).toBe(true)
    expect(document.documentElement.style.colorScheme).toBe('dark')
    expect(window.localStorage.getItem('batch-toolkit.theme')).toBe('dark')

    setThemeMode('light')
    expect(document.documentElement.classList.contains('dark')).toBe(false)
    expect(document.documentElement.style.colorScheme).toBe('light')

    setThemeMode('system')
    expect(cycleThemeMode()).toBe('light')
    expect(cycleThemeMode()).toBe('dark')
    expect(cycleThemeMode()).toBe('system')
  })

  it('reacts to system appearance only in system mode', () => {
    const media = createMatchMedia(false)
    window.matchMedia = vi.fn().mockReturnValue(media) as unknown as typeof window.matchMedia

    const { result, unmount } = renderHook(() => useTheme())
    expect(result.current.mode).toBe('system')
    expect(result.current.isDark).toBe(false)
    expect(document.documentElement.classList.contains('dark')).toBe(false)

    act(() => {
      media.toggle(true)
    })
    expect(result.current.isDark).toBe(true)
    expect(document.documentElement.classList.contains('dark')).toBe(true)

    act(() => {
      result.current.setThemeMode('light')
    })
    expect(result.current.isDark).toBe(false)

    act(() => {
      media.toggle(false)
      media.toggle(true)
    })
    expect(result.current.isDark).toBe(false)
    expect(document.documentElement.classList.contains('dark')).toBe(false)

    act(() => {
      result.current.setThemeMode('system')
    })
    expect(result.current.isDark).toBe(true)
    expect(document.documentElement.classList.contains('dark')).toBe(true)

    unmount()
    expect(media.listenerCount()).toBe(0)
  })
})
