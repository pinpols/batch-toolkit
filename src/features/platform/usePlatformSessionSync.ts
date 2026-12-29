import { useCallback, useLayoutEffect, useRef } from 'react'

import { statusIdentity } from '@/features/platform/platformTypes'
import type { PlatformSessionStatus } from '@/types/toolkit'

/**
 * 同步父组件与弹窗内的平台会话状态：
 * 内部发起的登录/切换租户/登出会立即更新 live 状态；父组件稍后回传的旧中间态不得回退 live 状态。
 */
export function usePlatformSessionSync(
  status: PlatformSessionStatus,
  onStatusChange: (next: PlatformSessionStatus) => void,
) {
  const onStatusChangeRef = useRef(onStatusChange)
  const statusRef = useRef(status)
  const lastPropStatusRef = useRef(status)
  const optimisticQueueRef = useRef<PlatformSessionStatus[]>([])

  useLayoutEffect(() => {
    onStatusChangeRef.current = onStatusChange
  })

  useLayoutEffect(() => {
    if (status === lastPropStatusRef.current) return
    const queue = optimisticQueueRef.current
    const propKey = statusIdentity(status)
    if (queue.length > 0) {
      const matchIndex = queue.findIndex(
        (item) => item === status || statusIdentity(item) === propKey,
      )
      if (matchIndex >= 0) {
        if (matchIndex === queue.length - 1) {
          optimisticQueueRef.current = []
          statusRef.current = status
        }
      } else if (propKey !== statusIdentity(lastPropStatusRef.current)) {
        optimisticQueueRef.current = []
        statusRef.current = status
      }
    } else {
      statusRef.current = status
    }
    lastPropStatusRef.current = status
  }, [status])

  const applyStatusToParent = useCallback((next: PlatformSessionStatus) => {
    optimisticQueueRef.current = [...optimisticQueueRef.current, next]
    statusRef.current = next
    onStatusChangeRef.current(next)
  }, [])

  return { statusRef, applyStatusToParent }
}
