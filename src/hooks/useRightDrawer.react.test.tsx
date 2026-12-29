import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import {
  DEFAULT_DRAWER_WIDTH,
  MIN_DRAWER_WIDTH,
  getRightDrawerState,
  inspectDetail,
  resetDrawerWidth,
  resetRightDrawerStateForTest,
  useRightDrawer,
} from '@/hooks/useRightDrawer'

describe('useRightDrawer (React)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    resetRightDrawerStateForTest()
  })

  it('keeps default width, open/close state and expansion animation classes', () => {
    const { result } = renderHook(() => useRightDrawer())
    expect(result.current.rightDrawerWidth).toBe(DEFAULT_DRAWER_WIDTH)
    expect(result.current.rightDrawerOpen).toBe(false)
    expect(result.current.rightDrawerShellStyle).toEqual({ width: '0px' })

    act(() => {
      result.current.openDrawer()
    })
    expect(result.current.rightDrawerOpen).toBe(true)
    expect(result.current.rightDrawerShellStyle).toEqual({
      width: `${DEFAULT_DRAWER_WIDTH}px`,
    })

    act(() => {
      result.current.toggleDrawerExpanded()
    })
    expect(result.current.rightDrawerExpanded).toBe(true)
    expect(result.current.rightDrawerShellStyle).toBeUndefined()
    expect(result.current.rightDrawerShellClass).toContain('inset-0')

    // 关闭抽屉时同步收起全宽展开态
    act(() => {
      result.current.closeDrawer()
    })
    expect(result.current.rightDrawerOpen).toBe(false)
    expect(result.current.rightDrawerExpanded).toBe(false)
  })

  it('clamps width to min/max bounds and persists to localStorage', () => {
    const { result } = renderHook(() => useRightDrawer())

    act(() => {
      result.current.setDrawerWidth(120)
    })
    expect(result.current.rightDrawerWidth).toBe(MIN_DRAWER_WIDTH)
    expect(window.localStorage.getItem('ottok.rightDrawer.width')).toBe(String(MIN_DRAWER_WIDTH))

    act(() => {
      result.current.setDrawerWidth(900, 600)
    })
    expect(result.current.rightDrawerWidth).toBe(600)
    expect(window.localStorage.getItem('ottok.rightDrawer.width')).toBe('600')

    act(() => {
      result.current.clampDrawerWidth(480)
    })
    expect(result.current.rightDrawerWidth).toBe(480)

    act(() => {
      result.current.toggleDrawerExpanded()
      result.current.resetDrawerWidth()
    })
    expect(result.current.rightDrawerWidth).toBe(DEFAULT_DRAWER_WIDTH)
    expect(result.current.rightDrawerExpanded).toBe(false)
    expect(window.localStorage.getItem('ottok.rightDrawer.width')).toBe(
      String(DEFAULT_DRAWER_WIDTH),
    )
  })

  it('loads persisted width and clamps to minimum on module init', async () => {
    vi.resetModules()
    window.localStorage.setItem('ottok.rightDrawer.width', '100')
    const fresh = await import('@/hooks/useRightDrawer')
    expect(fresh.getRightDrawerState().width).toBe(fresh.DEFAULT_DRAWER_WIDTH)

    vi.resetModules()
    window.localStorage.setItem('ottok.rightDrawer.width', '420')
    const persisted = await import('@/hooks/useRightDrawer')
    expect(persisted.getRightDrawerState().width).toBe(420)
  })

  it('exposes custom detail push/clear APIs used by business panels', () => {
    expect(getRightDrawerState().open).toBe(false)
    act(() => {
      inspectDetail({
        title: '异常行摘要',
        subtitle: 'orders.csv:42',
        fields: [{ label: '列数', value: '7' }],
      })
    })
    expect(getRightDrawerState().open).toBe(true)
    expect(getRightDrawerState().customDetail?.title).toBe('异常行摘要')

    const { result } = renderHook(() => useRightDrawer())
    act(() => {
      result.current.clearDetail()
    })
    expect(result.current.customDetail).toBeNull()
    expect(getRightDrawerState().open).toBe(true)

    act(() => {
      resetDrawerWidth()
    })
    expect(getRightDrawerState().width).toBe(DEFAULT_DRAWER_WIDTH)
  })
})
