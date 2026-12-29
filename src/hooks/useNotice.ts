import { useCallback, useEffect, useRef, useState } from 'react'

import type { WorkbenchNotice } from '@/components/layout/WorkbenchStatusBanners'
import { extractOutputPath } from '@/hooks/useWorkbenchPrefs'
import type { TaskSlot } from '@/stores/taskQueue'
import type { WorkbenchModule } from '@/types/toolkit'

interface ModuleNoticeRecord {
  kind: 'info' | 'error'
  message: string
  revealPath?: string
}

/**
 * 工作台全局提示与按模块记录的最近通知。
 * 信息类提示 5 秒自动关闭，鼠标悬停时暂停计时；错误提示保持常驻直到手动处理或切换模块。
 */
export function useNotice() {
  const [notice, setNoticeState] = useState<WorkbenchNotice | null>(null)
  const noticeRef = useRef<WorkbenchNotice | null>(null)
  const timerRef = useRef<number | null>(null)
  const lastModuleNoticeRef = useRef(new Map<TaskSlot, ModuleNoticeRecord>())

  const clearNoticeTimer = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current)
      timerRef.current = null
    }
  }, [])

  const scheduleNoticeAutoDismiss = useCallback(() => {
    clearNoticeTimer()
    if (noticeRef.current?.kind === 'info') {
      timerRef.current = window.setTimeout(() => {
        noticeRef.current = null
        setNoticeState(null)
        timerRef.current = null
      }, 5000)
    }
  }, [clearNoticeTimer])

  const showNotice = useCallback(
    (next: WorkbenchNotice) => {
      noticeRef.current = next
      setNoticeState(next)
      scheduleNoticeAutoDismiss()
    },
    [scheduleNoticeAutoDismiss],
  )

  const dismissNotice = useCallback(() => {
    clearNoticeTimer()
    noticeRef.current = null
    setNoticeState(null)
  }, [clearNoticeTimer])

  const notify = useCallback(
    (kind: 'info' | 'error', message: string, targetSlot?: TaskSlot) => {
      const revealPath = kind === 'info' ? extractOutputPath(message) : undefined
      if (targetSlot) {
        lastModuleNoticeRef.current.set(targetSlot, { kind, message, revealPath })
      }
      const targetModule = targetSlot && targetSlot !== 'platform' ? targetSlot : undefined
      showNotice({ kind, message, targetModule, revealPath })
    },
    [showNotice],
  )

  const clearLastModuleNotice = useCallback((slot: TaskSlot) => {
    lastModuleNoticeRef.current.delete(slot)
  }, [])

  const getLastModuleNotice = useCallback(
    (slot: TaskSlot): ModuleNoticeRecord | undefined => lastModuleNoticeRef.current.get(slot),
    [],
  )

  const clearNoticeForModule = useCallback(
    (module: WorkbenchModule) => {
      if (noticeRef.current && noticeRef.current.targetModule !== module) {
        dismissNotice()
      }
    },
    [dismissNotice],
  )

  useEffect(() => () => clearNoticeTimer(), [clearNoticeTimer])

  return {
    notice,
    showNotice,
    notify,
    dismissNotice,
    clearNoticeTimer,
    resumeNoticeTimer: scheduleNoticeAutoDismiss,
    clearNoticeForModule,
    clearLastModuleNotice,
    getLastModuleNotice,
  }
}
