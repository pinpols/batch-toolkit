import { ref } from 'vue'

import type { WorkbenchNotice } from '@/components/WorkbenchStatusBanners.vue'
import { extractOutputPath } from '@/composables/useWorkbenchPrefs'
import type { TaskSlot } from '@/types/toolkit'

/** 工作台顶部通知条状态与 5s 自动收起计时器。 */
export function useWorkbenchNotice() {
  const notice = ref<WorkbenchNotice | null>(null)
  let noticeTimer: number | null = null

  function clearNoticeTimer() {
    if (noticeTimer !== null) {
      window.clearTimeout(noticeTimer)
      noticeTimer = null
    }
  }

  function scheduleNoticeAutoDismiss() {
    clearNoticeTimer()
    if (notice.value?.kind === 'info') {
      noticeTimer = window.setTimeout(() => {
        notice.value = null
        noticeTimer = null
      }, 5000)
    }
  }

  function dismissNotice() {
    clearNoticeTimer()
    notice.value = null
  }

  function handleNotify(kind: 'info' | 'error', message: string, targetModule?: TaskSlot) {
    const revealPath = kind === 'info' ? extractOutputPath(message) : undefined
    notice.value = { kind, message, targetModule, revealPath }
    scheduleNoticeAutoDismiss()
  }

  return {
    notice,
    clearNoticeTimer,
    scheduleNoticeAutoDismiss,
    dismissNotice,
    handleNotify,
  }
}
