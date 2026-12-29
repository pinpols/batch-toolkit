import type { TaskOutcome } from '@/stores/taskQueue'
import type { TaskProgress } from '@/types/toolkit'

export interface InspectTaskCallbacks {
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}
