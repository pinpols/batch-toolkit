import { computed, onMounted, onUnmounted, ref } from 'vue'

import { syncWindowTheme } from '@/lib/ipc'

export type ThemeMode = 'system' | 'light' | 'dark'

const STORAGE_KEY = 'batch-toolkit.theme'

const mode = ref<ThemeMode>('system')
const systemDark = ref(false)
let mediaQuery: MediaQueryList | null = null
let refCount = 0

function readStoredMode(): ThemeMode {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY)
    if (raw === 'light' || raw === 'dark' || raw === 'system') {
      return raw
    }
  } catch {
    // Ignore storage access errors in restricted environments.
  }
  return 'system'
}

export function resolveIsDark(currentMode: ThemeMode, prefersDark: boolean): boolean {
  if (currentMode === 'dark') return true
  if (currentMode === 'light') return false
  return prefersDark
}

function applyTheme(instant = false) {
  const dark = resolveIsDark(mode.value, systemDark.value)
  const root = document.documentElement
  if (instant) {
    // 单帧原子切换：暂时关闭全页 CSS transition，避免各区域以不同时长变色导致闪烁
    root.classList.add('theme-switching')
  }
  root.classList.toggle('dark', dark)
  root.style.colorScheme = dark ? 'dark' : 'light'
  void syncWindowTheme(mode.value)
  if (instant) {
    void window.getComputedStyle(root).opacity
    window.requestAnimationFrame(() => {
      root.classList.remove('theme-switching')
    })
  }
}

function handleMediaChange(event: MediaQueryListEvent) {
  systemDark.value = event.matches
  applyTheme(true)
}

export function initTheme() {
  mode.value = readStoredMode()
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    mediaQuery = window.matchMedia('(prefers-color-scheme: dark)')
    systemDark.value = mediaQuery.matches
  }
  applyTheme(false)
}

export function setThemeMode(next: ThemeMode) {
  mode.value = next
  try {
    window.localStorage.setItem(STORAGE_KEY, next)
  } catch {
    // Ignore storage write errors.
  }
  applyTheme(true)
}

export function cycleThemeMode(): ThemeMode {
  const order: ThemeMode[] = ['system', 'light', 'dark']
  const next = order[(order.indexOf(mode.value) + 1) % order.length]
  setThemeMode(next)
  return next
}

export function useTheme() {
  const isDark = computed(() => resolveIsDark(mode.value, systemDark.value))

  onMounted(() => {
    if (refCount === 0) {
      initTheme()
      mediaQuery?.addEventListener('change', handleMediaChange)
    }
    refCount += 1
  })

  onUnmounted(() => {
    refCount = Math.max(0, refCount - 1)
    if (refCount === 0) {
      mediaQuery?.removeEventListener('change', handleMediaChange)
    }
  })

  return {
    mode,
    isDark,
    setThemeMode,
    cycleThemeMode,
  }
}
