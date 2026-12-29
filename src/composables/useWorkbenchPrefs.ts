import { computed, ref, watch } from 'vue'

import type { TaskSlot, WorkbenchModule } from '@/types/toolkit'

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

export const TASK_SLOT_TITLES: Record<TaskSlot, string> = {
  ...MODULE_TITLES,
  platform: '平台直投',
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

/**
 * 持久化工作台最近文件列表、上次所在功能模块与侧栏展开状态。
 */
export function useWorkbenchPrefs() {
  const initial = loadUiPrefs()
  const activeModule = ref<WorkbenchModule>(initial.activeModule)
  const sidebarOpen = ref(initial.sidebarOpen)
  const recentFiles = ref<string[]>(loadRecentFiles())
  const navHistory = ref<WorkbenchModule[]>([initial.activeModule])
  const navIndex = ref(0)
  let navigatingHistory = false

  const canGoBack = computed(() => navIndex.value > 0)
  const canGoForward = computed(() => navIndex.value < navHistory.value.length - 1)

  function goBack() {
    if (!canGoBack.value) return
    navigatingHistory = true
    navIndex.value -= 1
    activeModule.value = navHistory.value[navIndex.value]
  }

  function goForward() {
    if (!canGoForward.value) return
    navigatingHistory = true
    navIndex.value += 1
    activeModule.value = navHistory.value[navIndex.value]
  }

  watch(activeModule, (next) => {
    if (navigatingHistory) {
      navigatingHistory = false
      return
    }
    if (navHistory.value[navIndex.value] === next) return
    navHistory.value = [...navHistory.value.slice(0, navIndex.value + 1), next].slice(-30)
    navIndex.value = navHistory.value.length - 1
  })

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
    canGoBack,
    canGoForward,
    goBack,
    goForward,
    recordRecentFile,
    clearRecentFiles,
  }
}
