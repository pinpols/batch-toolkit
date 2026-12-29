import { useCallback, useRef, useState } from 'react'

import type { WorkbenchModule } from '@/types/toolkit'

const RECENT_STORAGE_KEY = 'ottok.recentFiles'
const UI_PREFS_STORAGE_KEY = 'ottok.uiPrefs'

export const MODULE_ORDER: WorkbenchModule[] = [
  'inspect',
  'sidecar',
  'explore',
  'transform',
  'reconcile',
  'maskMock',
  'recipe',
  'logOps',
  'rename',
]

export const MODULE_TITLES: Record<WorkbenchModule, string> = {
  inspect: '文件预检',
  sidecar: '清单验签',
  explore: '浏览检索',
  transform: '清洗转码',
  reconcile: '离线对账',
  maskMock: '脱敏造数',
  recipe: '流程编排',
  logOps: '大日志分析',
  rename: '批量重命名',
}

export const MODULE_GROUPS: Record<WorkbenchModule, string> = {
  inspect: '巡检与契约',
  sidecar: '巡检与契约',
  explore: '巡检与契约',
  transform: '加工与对账',
  reconcile: '加工与对账',
  maskMock: '加工与对账',
  recipe: '运维与批量',
  logOps: '运维与批量',
  rename: '运维与批量',
}

export function extractOutputPath(message: string): string | undefined {
  const match = message.match(/((?:[A-Za-z]:\\|\/)[^\s，。；、）】]+(?:\.[A-Za-z0-9_-]+)?)/)
  return match?.[1]
}

function loadRecentFiles(): string[] {
  try {
    const raw = window.localStorage.getItem(RECENT_STORAGE_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw) as unknown
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : []
  } catch {
    return []
  }
}

function loadUiPrefs(): { activeModule: WorkbenchModule; sidebarOpen: boolean } {
  try {
    const raw = window.localStorage.getItem(UI_PREFS_STORAGE_KEY)
    if (!raw) return { activeModule: 'inspect', sidebarOpen: true }
    const parsed = JSON.parse(raw) as { activeModule?: unknown; sidebarOpen?: unknown }
    const mod =
      typeof parsed.activeModule === 'string' &&
      MODULE_ORDER.includes(parsed.activeModule as WorkbenchModule)
        ? (parsed.activeModule as WorkbenchModule)
        : 'inspect'
    return {
      activeModule: mod,
      sidebarOpen: typeof parsed.sidebarOpen === 'boolean' ? parsed.sidebarOpen : true,
    }
  } catch {
    return { activeModule: 'inspect', sidebarOpen: true }
  }
}

function saveUiPrefs(activeModule: WorkbenchModule, sidebarOpen: boolean) {
  try {
    window.localStorage.setItem(UI_PREFS_STORAGE_KEY, JSON.stringify({ activeModule, sidebarOpen }))
  } catch {
    // 忽略受限环境存储异常
  }
}

/**
 * 持久化工作台最近文件列表、上次所在功能模块、侧栏展开状态与导航历史。
 */
export function useWorkbenchPrefs() {
  const [initial] = useState(loadUiPrefs)
  const [activeModule, setActiveModuleState] = useState<WorkbenchModule>(initial.activeModule)
  const [sidebarOpen, setSidebarOpenState] = useState<boolean>(initial.sidebarOpen)
  const [recentFiles, setRecentFiles] = useState<string[]>(loadRecentFiles)
  const [nav, setNav] = useState<{ history: WorkbenchModule[]; index: number }>(() => ({
    history: [initial.activeModule],
    index: 0,
  }))

  const activeModuleRef = useRef(activeModule)
  const sidebarOpenRef = useRef(sidebarOpen)
  const recentFilesRef = useRef(recentFiles)
  const navRef = useRef(nav)

  const canGoBack = nav.index > 0
  const canGoForward = nav.index < nav.history.length - 1

  const commitNav = useCallback((next: { history: WorkbenchModule[]; index: number }) => {
    navRef.current = next
    setNav(next)
  }, [])

  const setActiveModule = useCallback(
    (next: WorkbenchModule) => {
      const prev = activeModuleRef.current
      if (prev === next) return
      const current = navRef.current
      if (current.history[current.index] !== next) {
        const history = [...current.history.slice(0, current.index + 1), next].slice(-30)
        commitNav({ history, index: history.length - 1 })
      }
      activeModuleRef.current = next
      setActiveModuleState(next)
      saveUiPrefs(next, sidebarOpenRef.current)
    },
    [commitNav],
  )

  const setSidebarOpen = useCallback((next: boolean) => {
    const prev = sidebarOpenRef.current
    if (prev === next) return
    sidebarOpenRef.current = next
    setSidebarOpenState(next)
    saveUiPrefs(activeModuleRef.current, next)
  }, [])

  const toggleSidebar = useCallback(() => {
    setSidebarOpen(!sidebarOpenRef.current)
  }, [setSidebarOpen])

  const goBack = useCallback((): WorkbenchModule | null => {
    const current = navRef.current
    if (current.index <= 0) return null
    const index = current.index - 1
    const next = current.history[index]
    commitNav({ history: current.history, index })
    activeModuleRef.current = next
    setActiveModuleState(next)
    saveUiPrefs(next, sidebarOpenRef.current)
    return next
  }, [commitNav])

  const goForward = useCallback((): WorkbenchModule | null => {
    const current = navRef.current
    if (current.index >= current.history.length - 1) return null
    const index = current.index + 1
    const next = current.history[index]
    commitNav({ history: current.history, index })
    activeModuleRef.current = next
    setActiveModuleState(next)
    saveUiPrefs(next, sidebarOpenRef.current)
    return next
  }, [commitNav])

  const recordRecentFile = useCallback((path: string) => {
    const next = [path, ...recentFilesRef.current.filter((p) => p !== path)].slice(0, 8)
    recentFilesRef.current = next
    setRecentFiles(next)
    try {
      window.localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(next))
    } catch {
      // 忽略受限环境存储异常
    }
  }, [])

  const clearRecentFiles = useCallback(() => {
    recentFilesRef.current = []
    setRecentFiles([])
    try {
      window.localStorage.removeItem(RECENT_STORAGE_KEY)
    } catch {
      // 忽略受限环境存储异常
    }
  }, [])

  return {
    activeModule,
    sidebarOpen,
    recentFiles,
    canGoBack,
    canGoForward,
    goBack,
    goForward,
    setActiveModule,
    setSidebarOpen,
    toggleSidebar,
    recordRecentFile,
    clearRecentFiles,
  }
}
