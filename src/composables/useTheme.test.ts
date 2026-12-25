import { beforeEach, describe, expect, it } from 'vitest'

import { cycleThemeMode, initTheme, resolveIsDark, setThemeMode } from './useTheme'

describe('useTheme', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.style.colorScheme = ''
  })

  it('resolves dark state accurately across system, light, and dark modes', () => {
    expect(resolveIsDark('dark', false)).toBe(true)
    expect(resolveIsDark('light', true)).toBe(false)
    expect(resolveIsDark('system', true)).toBe(true)
    expect(resolveIsDark('system', false)).toBe(false)
  })

  it('applies .dark class and persists mode changes', () => {
    initTheme()
    setThemeMode('dark')
    expect(document.documentElement.classList.contains('dark')).toBe(true)
    expect(document.documentElement.style.colorScheme).toBe('dark')
    expect(window.localStorage.getItem('batch-toolkit.theme')).toBe('dark')

    setThemeMode('light')
    expect(document.documentElement.classList.contains('dark')).toBe(false)
    expect(document.documentElement.style.colorScheme).toBe('light')
  })

  it('cycles theme mode in order: system -> light -> dark -> system', () => {
    setThemeMode('system')
    expect(cycleThemeMode()).toBe('light')
    expect(cycleThemeMode()).toBe('dark')
    expect(cycleThemeMode()).toBe('system')
  })
})
