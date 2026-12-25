<script setup lang="ts">
import { AlertCircle, CheckCircle2, ExternalLink, X } from 'lucide-vue-next'

import TaskProgressBar from '@/components/TaskProgressBar.vue'
import type { RunningTask } from '@/composables/useTaskQueue'
import type { InterruptedTask, WorkbenchModule } from '@/types/toolkit'

export interface WorkbenchNotice {
  kind: 'info' | 'error'
  message: string
  targetModule?: WorkbenchModule
  revealPath?: string
}

defineProps<{
  showNeedsFileHint: boolean
  interruptedTasks: InterruptedTask[]
  fatalError: string | null
  runningTasks: RunningTask[]
  activeModule: WorkbenchModule
  moduleTitles: Record<WorkbenchModule, string>
  notice: WorkbenchNotice | null
}>()

const emit = defineEmits<{
  pickFile: []
  recoverInterrupted: []
  dismissInterrupted: []
  dismissFatal: []
  jumpModule: [module: WorkbenchModule]
  cancelTask: [taskId: string]
  revealPath: [path: string]
  dismissNotice: []
  pauseNoticeTimer: []
  resumeNoticeTimer: []
}>()
</script>

<template>
  <div
    v-if="showNeedsFileHint"
    class="flex shrink-0 items-center justify-between gap-3 rounded-xl border border-[var(--border)]/80 bg-[var(--card)]/75 px-4 py-2.5 text-xs text-[var(--muted-foreground)]"
  >
    <span> 还没有选择文件：把文件拖进窗口，或按 <kbd class="font-mono">⌘O</kbd> 选择 </span>
    <button
      type="button"
      class="cursor-pointer rounded-lg border border-[var(--primary)]/40 bg-[var(--primary)]/12 px-2.5 py-1 text-[11px] font-medium text-[var(--primary)] transition hover:bg-[var(--primary)]/20"
      @click="emit('pickFile')"
    >
      选择文件
    </button>
  </div>

  <div
    v-if="interruptedTasks.length > 0"
    class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[var(--warning)]/40 bg-[var(--warning)]/10 px-4 py-2.5 text-xs text-[var(--foreground)]"
  >
    <span class="min-w-0 truncate">
      检测到上次异常退出时有 {{ interruptedTasks.length }} 个未完成任务（{{
        interruptedTasks.map((t) => t.label).join('、')
      }}），输出文件已自动原子保护。
    </span>
    <div class="flex shrink-0 items-center gap-2">
      <button
        type="button"
        class="cursor-pointer rounded-md bg-[var(--warning)]/20 px-2 py-0.5 text-[11px] font-medium text-[var(--foreground)] transition hover:opacity-85"
        @click="emit('recoverInterrupted')"
      >
        回到任务页
      </button>
      <button
        type="button"
        class="cursor-pointer rounded-md px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] hover:text-[var(--foreground)]"
        @click="emit('dismissInterrupted')"
      >
        忽略
      </button>
    </div>
  </div>

  <div
    v-if="fatalError"
    class="flex items-center justify-between gap-3 rounded-xl border border-[var(--destructive)]/40 bg-[var(--destructive)]/10 px-4 py-3 text-xs text-[var(--destructive)]"
  >
    <span class="truncate">界面发生意外异常：{{ fatalError }}</span>
    <button
      type="button"
      class="shrink-0 cursor-pointer rounded-lg border border-[var(--destructive)]/40 px-2.5 py-1 text-[11px] font-medium transition hover:bg-[var(--destructive)]/15"
      @click="emit('dismissFatal')"
    >
      忽略并恢复
    </button>
  </div>

  <div v-if="runningTasks.length > 0" class="flex shrink-0 flex-col gap-2">
    <TaskProgressBar
      v-for="task in runningTasks"
      :key="task.id"
      :label="task.label"
      :module-title="moduleTitles[task.module]"
      :is-current-module="activeModule === task.module"
      :progress="task.progress"
      @jump="emit('jumpModule', task.module)"
      @cancel="emit('cancelTask', task.id)"
    />
  </div>

  <Transition name="notice-slide">
    <div
      v-if="notice"
      class="flex items-center justify-between gap-2 rounded-lg border px-3.5 py-2 text-xs"
      :class="
        notice.kind === 'error'
          ? 'border-[var(--destructive)]/30 bg-[var(--destructive)]/10 text-[var(--destructive)]'
          : 'border-[var(--primary)]/25 bg-[var(--primary)]/10 text-[var(--primary)]'
      "
      @mouseenter="emit('pauseNoticeTimer')"
      @mouseleave="emit('resumeNoticeTimer')"
    >
      <div class="flex min-w-0 items-center gap-2">
        <AlertCircle v-if="notice.kind === 'error'" class="h-3.5 w-3.5 shrink-0" />
        <CheckCircle2 v-else class="h-3.5 w-3.5 shrink-0" />
        <span class="truncate">{{ notice.message }}</span>
        <button
          v-if="notice.revealPath"
          type="button"
          class="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-md bg-[var(--primary)]/14 px-2 py-0.5 text-[11px] font-medium text-[var(--primary)] transition hover:opacity-85"
          @click="notice?.revealPath && emit('revealPath', notice.revealPath)"
        >
          <ExternalLink class="h-3 w-3" /> 打开位置
        </button>
        <button
          v-if="notice.targetModule && notice.targetModule !== activeModule"
          type="button"
          class="shrink-0 cursor-pointer rounded-md bg-[var(--primary)]/14 px-2 py-0.5 text-[11px] font-medium text-[var(--primary)] transition hover:opacity-85"
          @click="
            () => {
              if (notice?.targetModule) emit('jumpModule', notice.targetModule)
              emit('dismissNotice')
            }
          "
        >
          查看结果 →
        </button>
      </div>
      <button
        type="button"
        class="inline-flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded opacity-70 transition hover:opacity-100"
        title="关闭提示 (Esc)"
        @click="emit('dismissNotice')"
      >
        <X class="h-3 w-3" />
      </button>
    </div>
  </Transition>
</template>
