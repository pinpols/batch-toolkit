import { useEffect, useRef } from 'react'

import { listenFileDrop } from '@/lib/ipc'
import { listenDeepLink, listenMenuAction } from '@/lib/ipcOps'
import type { DeepLinkPayload } from '@/types/toolkit'

const MENU_ACTIONS = [
  'open-file',
  'open-tips',
  'open-settings',
  'check-update',
  'open-logs',
  'command-palette',
  'toggle-sidebar',
  'toggle-theme',
] as const

export interface DesktopEventHandlers {
  onDrop: (paths: string[]) => void
  onHover: (hovering: boolean) => void
  onMenuAction: (action: string) => void
  onDeepLink: (payload: DeepLinkPayload) => void
}

/**
 * 根层监听注册：拖放、原生菜单、深链。
 * 严格保证卸载或 StrictMode 重挂载时，已完成的监听立即注销、尚未完成的注册在返回后立即注销，
 * 并且注销/卸载后即使底层误触发回调也不会再进入业务处理。
 */
export function useDesktopEvents(handlers: DesktopEventHandlers) {
  const handlersRef = useRef(handlers)
  useEffect(() => {
    handlersRef.current = handlers
  })

  useEffect(() => {
    let disposed = false
    const disposers = new Set<() => void>()

    const register = (start: () => Promise<() => void>) => {
      let pending: Promise<() => void>
      try {
        pending = start()
      } catch {
        return
      }
      Promise.resolve(pending)
        .then((unlisten) => {
          if (typeof unlisten !== 'function') return
          if (disposed) {
            try {
              unlisten()
            } catch {
              // 忽略注销异常
            }
            return
          }
          disposers.add(unlisten)
        })
        .catch(() => {
          // 注册失败（如非桌面环境）静默降级，不影响离线功能
        })
    }

    register(() =>
      listenFileDrop(
        (paths) => {
          if (!disposed) handlersRef.current.onDrop(paths)
        },
        (hovering) => {
          if (!disposed) handlersRef.current.onHover(hovering)
        },
      ),
    )
    register(() =>
      listenMenuAction(
        Object.fromEntries(
          MENU_ACTIONS.map((action) => [
            action,
            () => {
              if (!disposed) handlersRef.current.onMenuAction(action)
            },
          ]),
        ),
      ),
    )
    register(() =>
      listenDeepLink((payload) => {
        if (!disposed) handlersRef.current.onDeepLink(payload)
      }),
    )

    return () => {
      disposed = true
      for (const unlisten of disposers) {
        try {
          unlisten()
        } catch {
          // 忽略注销异常
        }
      }
      disposers.clear()
    }
  }, [])
}
