import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'

import { useWorkbenchPrefs } from '@/hooks/useWorkbenchPrefs'

describe('useWorkbenchPrefs (React)', () => {
  beforeEach(() => {
    window.localStorage.clear()
  })

  it('falls back to safe defaults for missing or malformed storage', () => {
    const { result, unmount } = renderHook(() => useWorkbenchPrefs())
    expect(result.current.activeModule).toBe('inspect')
    expect(result.current.sidebarOpen).toBe(true)
    expect(result.current.recentFiles).toEqual([])
    expect(result.current.canGoBack).toBe(false)
    expect(result.current.canGoForward).toBe(false)
    unmount()

    window.localStorage.setItem(
      'ottok.uiPrefs',
      JSON.stringify({ activeModule: 'unknown', sidebarOpen: 'yes' }),
    )
    window.localStorage.setItem('ottok.recentFiles', '{bad json')
    const fallback = renderHook(() => useWorkbenchPrefs())
    expect(fallback.result.current.activeModule).toBe('inspect')
    expect(fallback.result.current.sidebarOpen).toBe(true)
    expect(fallback.result.current.recentFiles).toEqual([])
    fallback.unmount()
  })

  it('hydrates saved module and sidebar state', () => {
    window.localStorage.setItem(
      'ottok.uiPrefs',
      JSON.stringify({ activeModule: 'logOps', sidebarOpen: false }),
    )
    window.localStorage.setItem('ottok.recentFiles', JSON.stringify(['/data/a.csv', 42]))
    const { result, unmount } = renderHook(() => useWorkbenchPrefs())
    expect(result.current.activeModule).toBe('logOps')
    expect(result.current.sidebarOpen).toBe(false)
    expect(result.current.recentFiles).toEqual(['/data/a.csv'])
    unmount()
  })

  it('persists module and sidebar changes and supports back/forward history', () => {
    const { result } = renderHook(() => useWorkbenchPrefs())

    act(() => {
      result.current.setActiveModule('inspect')
    })
    // 相同模块不产生重复历史
    expect(result.current.canGoBack).toBe(false)

    act(() => {
      result.current.setActiveModule('sidecar')
      result.current.setActiveModule('explore')
    })
    expect(result.current.activeModule).toBe('explore')
    expect(result.current.canGoBack).toBe(true)
    expect(result.current.canGoForward).toBe(false)
    expect(JSON.parse(window.localStorage.getItem('ottok.uiPrefs') ?? '{}')).toEqual({
      activeModule: 'explore',
      sidebarOpen: true,
    })

    act(() => {
      result.current.toggleSidebar()
    })
    expect(result.current.sidebarOpen).toBe(false)
    expect(JSON.parse(window.localStorage.getItem('ottok.uiPrefs') ?? '{}')).toEqual({
      activeModule: 'explore',
      sidebarOpen: false,
    })

    act(() => {
      const previous = result.current.goBack()
      expect(previous).toBe('sidecar')
    })
    expect(result.current.activeModule).toBe('sidecar')
    expect(result.current.canGoForward).toBe(true)

    act(() => {
      const previous = result.current.goBack()
      expect(previous).toBe('inspect')
    })
    act(() => {
      const next = result.current.goForward()
      expect(next).toBe('sidecar')
    })
    expect(result.current.activeModule).toBe('sidecar')

    // 历史前进后切换新模块会截断前向历史
    act(() => {
      result.current.setActiveModule('rename')
    })
    expect(result.current.canGoForward).toBe(false)
  })

  it('maintains a bounded, deduplicated recent files list', () => {
    const { result } = renderHook(() => useWorkbenchPrefs())

    act(() => {
      result.current.recordRecentFile('/data/a.csv')
      result.current.recordRecentFile('/data/b.csv')
      result.current.recordRecentFile('/data/a.csv')
    })
    expect(result.current.recentFiles).toEqual(['/data/a.csv', '/data/b.csv'])
    expect(JSON.parse(window.localStorage.getItem('ottok.recentFiles') ?? '[]')).toEqual([
      '/data/a.csv',
      '/data/b.csv',
    ])

    act(() => {
      for (let i = 0; i < 10; i += 1) result.current.recordRecentFile(`/data/f-${i}.csv`)
    })
    expect(result.current.recentFiles).toHaveLength(8)
    expect(result.current.recentFiles[0]).toBe('/data/f-9.csv')

    act(() => {
      result.current.clearRecentFiles()
    })
    expect(result.current.recentFiles).toEqual([])
    expect(window.localStorage.getItem('ottok.recentFiles')).toBeNull()
  })
})
