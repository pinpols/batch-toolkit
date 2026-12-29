import { useEffect, useRef } from 'react'

import { MODULE_ORDER } from '@/hooks/useWorkbenchPrefs'
import { checkAppUpdate } from '@/lib/ipcOps'
import type { WorkbenchModule } from '@/types/toolkit'

export function runSilentUpdateCheck(
  notify: (kind: 'info' | 'error', message: string) => void,
): void {
  notify('info', '正在检查更新…')
  void checkAppUpdate()
    .then((r) =>
      notify(
        'info',
        r.hasUpdate
          ? `发现新版本 v${r.latestVersion}（当前 v${r.currentVersion}），请前往设置下载更新`
          : `当前已是最新版本 v${r.currentVersion}${r.notes ? `（${r.notes}）` : ''}`,
      ),
    )
    .catch((e) => notify('error', String(e)))
}

export interface WorkbenchShortcutHandlers {
  onEscape: () => void
  onTogglePalette: () => void
  onPickFile: () => void
  onToggleSettings: () => void
  onToggleSidebar: () => void
  onToggleRightDrawer: () => void
  onToggleTheme: () => void
  onSelectModule: (mod: WorkbenchModule) => void
}

/** 统一注册工作台全局快捷键（Esc / ⌘K / ⌘O / ⌘, / ⌘\ / ⌘⇧D / ⌘1~9） */
export function useWorkbenchShortcuts(handlers: WorkbenchShortcutHandlers) {
  const handlersRef = useRef(handlers)
  useEffect(() => {
    handlersRef.current = handlers
  })

  useEffect(() => {
    function handleKeydown(event: KeyboardEvent) {
      if (event.defaultPrevented) return
      const handlers = handlersRef.current
      const meta = event.metaKey || event.ctrlKey
      const target = event.target as HTMLElement | null
      const inInput =
        target?.tagName === 'INPUT' ||
        target?.tagName === 'TEXTAREA' ||
        target?.tagName === 'SELECT' ||
        Boolean(target?.isContentEditable)

      if (event.key === 'Escape') return handlers.onEscape()
      if (!meta) return

      const key = event.key.toLowerCase()
      if (key === 'k') return void (event.preventDefault(), handlers.onTogglePalette())
      if (key === 'o') return void (event.preventDefault(), handlers.onPickFile())
      if (key === ',') return void (event.preventDefault(), handlers.onToggleSettings())
      if (event.shiftKey && key === '\\') {
        return void (event.preventDefault(), handlers.onToggleRightDrawer())
      }
      if (!event.shiftKey && (key === '\\' || (key === 'b' && !inInput))) {
        return void (event.preventDefault(), handlers.onToggleSidebar())
      }
      if (event.shiftKey && key === 'd') {
        return void (event.preventDefault(), handlers.onToggleTheme())
      }
      if (!event.shiftKey && key >= '1' && key <= '9') {
        const mod = MODULE_ORDER[Number(key) - 1]
        if (mod) return void (event.preventDefault(), handlers.onSelectModule(mod))
      }
    }

    window.addEventListener('keydown', handleKeydown)
    return () => window.removeEventListener('keydown', handleKeydown)
  }, [])
}
