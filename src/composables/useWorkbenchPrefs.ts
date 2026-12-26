import { ref, watch } from 'vue'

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

/**
 * 持久化工作台最近文件列表、上次所在功能模块与侧栏展开状态。
 */
export function useWorkbenchPrefs() {
  const initial = loadUiPrefs()
  const activeModule = ref<WorkbenchModule>(initial.activeModule)
  const sidebarOpen = ref(initial.sidebarOpen)
  const recentFiles = ref<string[]>(loadRecentFiles())

  function savePrefs() {
    try {
      window.localStorage.setItem(
        UI_PREFS_STORAGE_KEY,
        JSON.stringify({ activeModule: activeModule.value, sidebarOpen: sidebarOpen.value }),
      )
    } catch {
      // 忽略受限环境存储异常
    }
  }

  function recordRecentFile(path: string) {
    const next = [path, ...recentFiles.value.filter((p) => p !== path)].slice(0, 8)
    recentFiles.value = next
    try {
      window.localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(next))
    } catch {
      // 忽略受限环境存储异常
    }
  }

  function clearRecentFiles() {
    recentFiles.value = []
    try {
      window.localStorage.removeItem(RECENT_STORAGE_KEY)
    } catch {
      // 忽略受限环境存储异常
    }
  }

  watch([activeModule, sidebarOpen], savePrefs)

  return {
    activeModule,
    sidebarOpen,
    recentFiles,
    recordRecentFile,
    clearRecentFiles,
  }
}
