import { useEffect, useSyncExternalStore } from 'react'

import { syncWindowTheme } from '@/lib/ipc'

export type ThemeMode = 'system' | 'light' | 'dark'

const STORAGE_KEY = 'batch-toolkit.theme'

let mode: ThemeMode = 'system'
let systemDark = false
let mediaQuery: MediaQueryList | null = null
let refCount = 0
const listeners = new Set<() => void>()

function emitChange() {
  for (const listener of listeners) listener()
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

function readStoredMode(): ThemeMode {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY)
    if (raw === 'light' || raw === 'dark' || raw === 'system') {
      return raw
    }
  } catch {
    // 忽略受限环境存储异常
  }
  return 'system'
}

export function resolveIsDark(currentMode: ThemeMode, prefersDark: boolean): boolean {
  if (currentMode === 'dark') return true
  if (currentMode === 'light') return false
  return prefersDark
}

function applyTheme(instant = false) {
  const dark = resolveIsDark(mode, systemDark)
  const root = document.documentElement
  if (instant) {
    // 单帧原子切换：暂时关闭全页 CSS transition，避免各区域以不同时长变色导致闪烁
    root.classList.add('theme-switching')
  }
  root.classList.toggle('dark', dark)
  root.style.colorScheme = dark ? 'dark' : 'light'
  void syncWindowTheme(mode)
  if (instant) {
    void window.getComputedStyle(root).opacity
    window.requestAnimationFrame(() => {
      root.classList.remove('theme-switching')
    })
  }
}

function handleMediaChange(event: MediaQueryListEvent) {
  systemDark = event.matches
  if (mode === 'system') {
    applyTheme(true)
  }
  emitChange()
}

export function initTheme() {
  mode = readStoredMode()
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    mediaQuery = window.matchMedia('(prefers-color-scheme: dark)')
    systemDark = mediaQuery.matches
  } else {
    systemDark = false
  }
  applyTheme(false)
  emitChange()
}

export function setThemeMode(next: ThemeMode) {
  mode = next
  try {
    window.localStorage.setItem(STORAGE_KEY, next)
  } catch {
    // 忽略受限环境存储异常
  }
  applyTheme(true)
  emitChange()
}

export function cycleThemeMode(): ThemeMode {
  const order: ThemeMode[] = ['system', 'light', 'dark']
  const next = order[(order.indexOf(mode) + 1) % order.length]
  setThemeMode(next)
  return next
}

export function useTheme() {
  const currentMode = useSyncExternalStore(
    subscribe,
    () => mode,
    () => 'system' as ThemeMode,
  )
  const isDark = useSyncExternalStore(
    subscribe,
    () => resolveIsDark(mode, systemDark),
    () => false,
  )

  useEffect(() => {
    if (refCount === 0) {
      initTheme()
      mediaQuery?.addEventListener('change', handleMediaChange)
    }
    refCount += 1
    return () => {
      refCount = Math.max(0, refCount - 1)
      if (refCount === 0) {
        mediaQuery?.removeEventListener('change', handleMediaChange)
      }
    }
  }, [])

  return {
    mode: currentMode,
    isDark,
    setThemeMode,
    cycleThemeMode,
  }
}
