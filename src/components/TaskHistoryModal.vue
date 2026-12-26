<script setup lang="ts">
import { ref, watch } from 'vue'
import { ClipboardList, ExternalLink, FolderOpen, Trash2, X } from 'lucide-vue-next'

import UiButton from '@/components/ui/UiButton.vue'
import { clearTaskHistory, listTaskHistory } from '@/lib/ipc'
import { openLocalDataDir } from '@/lib/ipcOps'
import type { TaskHistoryRecord, WorkbenchModule } from '@/types/toolkit'

const props = defineProps<{
  open: boolean
}>()

const emit = defineEmits<{
  close: []
  openFile: [path: string, module?: WorkbenchModule]
  revealPath: [path: string]
  notify: [kind: 'info' | 'error', message: string]
}>()

const MODULE_LABELS: Record<string, string> = {
  inspect: '文件预检',
  sidecar: '清单验签',
  explore: '浏览检索',
  transform: '清洗转换',
  reconcile: '离线对账',
  maskMock: '脱敏造数',
  logOps: '日志分析',
  rename: '批量重命名',
  recipe: '流程编排',
}

const records = ref<TaskHistoryRecord[]>([])
const loading = ref(false)

async function refresh() {
  loading.value = true
  try {
    records.value = await listTaskHistory(100)
  } finally {
    loading.value = false
  }
}

async function handleClear() {
  try {
    await clearTaskHistory()
    records.value = []
    emit('notify', 'info', '已清空本地任务历史')
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function handleOpenDataDir() {
  try {
    await openLocalDataDir()
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

function formatTime(ts: number): string {
  try {
    return new Date(ts).toLocaleString('zh-CN', {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    })
  } catch {
    return String(ts)
  }
}

function formatHistoryLabel(raw: string): string {
  return raw
    .replace(/^正在/, '')
    .replace(/[….\s]+$/, '')
    .trim()
}

function statusDotClass(status: TaskHistoryRecord['status']): string {
  if (status === 'success') return 'bg-[var(--success)]'
  if (status === 'error') return 'bg-[var(--destructive)]'
  return 'bg-[var(--warning)]'
}

function statusLabel(status: TaskHistoryRecord['status']): string {
  if (status === 'success') return '成功'
  if (status === 'error') return '失败'
  return '已取消'
}

watch(
  () => props.open,
  (val) => {
    if (val) void refresh()
  },
)
</script>

<template>
  <Transition name="overlay-fade">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/35 px-4 backdrop-blur-xs"
      @mousedown.self="emit('close')"
    >
      <div
        class="flex max-h-[82vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl"
      >
        <div
          class="flex items-center justify-between border-b border-[var(--border)]/80 px-4 py-2.5 text-xs"
        >
          <div class="flex items-center gap-2 font-semibold text-[var(--foreground)]">
            <ClipboardList class="h-4 w-4 text-[var(--primary)]" />
            <span>任务历史</span>
            <span
              v-if="records.length > 0"
              class="font-mono text-[11px] font-normal tabular text-[var(--muted-foreground)]"
            >
              {{ records.length }}
            </span>
          </div>
          <div class="flex items-center gap-1">
            <UiButton size="sm" variant="ghost" @click="handleOpenDataDir">
              <FolderOpen class="h-3.5 w-3.5" /> 打开目录
            </UiButton>
            <UiButton v-if="records.length > 0" size="sm" variant="ghost" @click="handleClear">
              <Trash2 class="h-3.5 w-3.5" /> 清空
            </UiButton>
            <button
              type="button"
              class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              aria-label="关闭历史窗口"
              @click="emit('close')"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div class="flex-1 overflow-y-auto">
          <div v-if="loading" class="py-10 text-center text-xs text-[var(--muted-foreground)]">
            正在读取本地历史记录…
          </div>
          <div
            v-else-if="records.length === 0"
            class="flex flex-col items-center gap-1.5 py-14 text-center"
          >
            <div class="text-xs font-medium text-[var(--foreground)]">暂无执行记录</div>
            <p class="text-[11px] text-[var(--muted-foreground)]">任务完成后将自动记录于本地</p>
          </div>
          <div v-else class="divide-y divide-[var(--border)]/60">
            <div
              v-for="item in records"
              :key="item.id"
              class="px-4 py-2.5 text-xs transition hover:bg-[var(--muted)]/35"
            >
              <div class="flex items-center justify-between gap-3">
                <div class="flex min-w-0 items-center gap-2">
                  <span
                    class="h-2 w-2 shrink-0 rounded-full"
                    :class="statusDotClass(item.status)"
                    :title="statusLabel(item.status)"
                  />
                  <span class="truncate font-medium text-[var(--foreground)]">
                    {{ formatHistoryLabel(item.label) }}
                  </span>
                  <span
                    class="shrink-0 rounded bg-[var(--muted)]/80 px-1.5 py-0.5 text-[11px] leading-none text-[var(--muted-foreground)]"
                  >
                    {{ MODULE_LABELS[item.module] || item.module }}
                  </span>
                </div>
                <span class="shrink-0 font-mono text-[11px] tabular text-[var(--muted-foreground)]">
                  {{ formatTime(item.timestampMs) }} · {{ item.durationMs }}ms
                </span>
              </div>

              <div class="mt-1 flex items-center justify-between gap-3 pl-4">
                <p
                  class="min-w-0 flex-1 truncate text-[11px] text-[var(--muted-foreground)]"
                  :title="item.summary"
                >
                  {{ item.summary || '已完成' }}
                </p>
                <div
                  v-if="item.inputPath || item.outputPath"
                  class="flex shrink-0 items-center gap-1.5"
                >
                  <button
                    v-if="item.inputPath"
                    type="button"
                    class="inline-flex min-h-6 cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
                    :title="item.inputPath"
                    @click="
                      () => {
                        if (item.inputPath) {
                          emit('openFile', item.inputPath, item.module as WorkbenchModule)
                          emit('close')
                        }
                      }
                    "
                  >
                    <FolderOpen class="h-3 w-3" />
                    重开
                  </button>
                  <button
                    v-if="item.outputPath"
                    type="button"
                    class="inline-flex min-h-6 cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-[var(--primary)] transition hover:bg-[var(--primary)]/10"
                    :title="item.outputPath"
                    @click="item.outputPath && emit('revealPath', item.outputPath)"
                  >
                    <ExternalLink class="h-3 w-3" />
                    输出位置
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>
