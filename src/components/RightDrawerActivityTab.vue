<script setup lang="ts">
import { ref, watch } from 'vue'
import { FolderOpen, Trash2 } from 'lucide-vue-next'

import type { RunningTask } from '@/composables/useTaskQueue'
import { clearTaskHistory, listTaskHistory } from '@/lib/ipc'
import { openLocalDataDir } from '@/lib/ipcOps'
import type { TaskHistoryRecord, WorkbenchModule } from '@/types/toolkit'

const props = defineProps<{
  active: boolean
  runningTasks: RunningTask[]
  moduleTitles: Record<WorkbenchModule, string>
  historyVersion: number
}>()

const emit = defineEmits<{
  openFile: [path: string, module?: WorkbenchModule]
  revealPath: [path: string]
  jumpModule: [module: WorkbenchModule]
  cancelTask: [taskId: string]
  notify: [kind: 'info' | 'error', message: string]
}>()

const records = ref<TaskHistoryRecord[]>([])
const loadingHistory = ref(false)

async function refreshHistory() {
  loadingHistory.value = true
  try {
    records.value = await listTaskHistory(60)
  } finally {
    loadingHistory.value = false
  }
}

async function handleOpenDataDir() {
  try {
    await openLocalDataDir()
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function handleClearHistory() {
  try {
    await clearTaskHistory()
    records.value = []
    emit('notify', 'info', '已清空本地任务历史')
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

const formatTime = (ts: number) =>
  new Date(ts).toLocaleString('zh-CN', {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })

const formatHistoryLabel = (raw: string) =>
  raw
    .replace(/^正在/, '')
    .replace(/[….\s]+$/, '')
    .trim()

const statusDotClass = (s: TaskHistoryRecord['status']) =>
  s === 'success'
    ? 'bg-[var(--success)]'
    : s === 'error'
      ? 'bg-[var(--destructive)]'
      : 'bg-[var(--warning)]'

watch(
  () => [props.active, props.historyVersion] as const,
  ([isActive]) => {
    if (isActive) void refreshHistory()
  },
  { immediate: true },
)
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col text-xs">
    <div
      v-if="runningTasks.length > 0"
      class="flex shrink-0 flex-col gap-2 border-b border-[var(--border)]/50 p-3"
    >
      <div class="text-[11px] font-medium text-[var(--muted-foreground)]">
        运行中（{{ runningTasks.length }}）
      </div>
      <div
        v-for="task in runningTasks"
        :key="task.id"
        class="rounded-lg border border-[var(--primary)]/25 bg-[var(--primary)]/6 p-2"
      >
        <div class="flex items-center justify-between gap-2">
          <button
            type="button"
            class="min-w-0 truncate text-left text-[11px] font-medium text-[var(--foreground)] hover:text-[var(--primary)]"
            @click="emit('jumpModule', task.module)"
          >
            {{ moduleTitles[task.module] }} · {{ task.label }}
          </button>
          <button
            type="button"
            class="shrink-0 cursor-pointer text-[11px] text-[var(--destructive)] hover:underline"
            @click="emit('cancelTask', task.id)"
          >
            取消
          </button>
        </div>
        <div
          v-if="task.progress"
          class="mt-1.5 h-1 w-full overflow-hidden rounded-full bg-[var(--muted)]"
        >
          <div
            class="h-full rounded-full bg-[var(--primary)] transition-[width] duration-150"
            :style="{
              width: `${
                task.progress.totalBytes > 0
                  ? Math.min(
                      100,
                      Math.round((task.progress.bytesProcessed / task.progress.totalBytes) * 100),
                    )
                  : 0
              }%`,
            }"
          />
        </div>
      </div>
    </div>

    <div
      class="flex shrink-0 items-center justify-between border-b border-[var(--border)]/45 px-3 py-2"
    >
      <span class="text-[11px] font-medium text-[var(--muted-foreground)]">
        最近记录<span v-if="records.length > 0" class="ml-1 font-mono tabular"
          >({{ records.length }})</span
        >
      </span>
      <div class="flex items-center gap-0.5">
        <button
          type="button"
          class="inline-flex h-6 cursor-pointer items-center gap-1 rounded-md px-1.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
          @click="handleOpenDataDir"
        >
          <FolderOpen class="h-3 w-3" :stroke-width="1.6" /> 目录
        </button>
        <button
          v-if="records.length > 0"
          type="button"
          class="inline-flex h-6 cursor-pointer items-center gap-1 rounded-md px-1.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--destructive)]/10 hover:text-[var(--destructive)]"
          @click="handleClearHistory"
        >
          <Trash2 class="h-3 w-3" :stroke-width="1.6" /> 清空
        </button>
      </div>
    </div>

    <div class="flex-1 overflow-y-auto p-2">
      <div
        v-if="loadingHistory"
        class="flex min-h-full items-center justify-center pb-12 text-[11px] text-[var(--muted-foreground)]"
      >
        读取中…
      </div>
      <div
        v-else-if="records.length === 0"
        class="flex min-h-full flex-col items-center justify-center gap-1.5 pb-12 text-[11px] text-[var(--muted-foreground)]"
      >
        暂无任务记录
      </div>
      <div v-else class="flex flex-col gap-1">
        <div
          v-for="item in records"
          :key="item.id"
          class="group rounded-lg px-2.5 py-2 transition hover:bg-[var(--muted)]/55"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex min-w-0 items-center gap-1.5">
              <span
                class="h-1.5 w-1.5 shrink-0 rounded-full"
                :class="statusDotClass(item.status)"
              />
              <span class="truncate text-xs font-medium text-[var(--foreground)]">
                {{ formatHistoryLabel(item.label) }}
              </span>
              <span
                class="shrink-0 rounded bg-[var(--muted)]/85 px-1.5 py-0.5 text-[11px] leading-none text-[var(--muted-foreground)]"
              >
                {{ moduleTitles[item.module as WorkbenchModule] || item.module }}
              </span>
            </div>
            <span class="shrink-0 font-mono text-[11px] tabular text-[var(--muted-foreground)]">
              {{ formatTime(item.timestampMs) }}
            </span>
          </div>
          <div class="mt-1 flex items-center justify-between gap-2 pl-3">
            <p
              class="min-w-0 truncate text-[11px] text-[var(--muted-foreground)]"
              :title="item.summary"
            >
              {{ item.summary || '已完成' }}
            </p>
            <div
              v-if="item.inputPath || item.outputPath"
              class="flex shrink-0 items-center gap-1 opacity-75 transition group-hover:opacity-100"
            >
              <button
                v-if="item.inputPath"
                type="button"
                class="cursor-pointer rounded px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--card)] hover:text-[var(--foreground)]"
                @click="emit('openFile', item.inputPath, item.module as WorkbenchModule)"
              >
                重开
              </button>
              <button
                v-if="item.outputPath"
                type="button"
                class="cursor-pointer rounded px-1.5 py-0.5 text-[11px] font-medium text-[var(--primary)] transition hover:bg-[var(--primary)]/10"
                @click="emit('revealPath', item.outputPath)"
              >
                定位
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
