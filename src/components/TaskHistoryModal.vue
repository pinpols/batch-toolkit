<script setup lang="ts">
import { ref, watch } from 'vue'
import { ClipboardList, ExternalLink, FolderOpen, Trash2, X } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { clearTaskHistory, listTaskHistory } from '@/lib/ipc'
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
  transform: '清洗转码',
  reconcile: '离线对账',
  maskMock: '脱敏造数',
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
    emit('notify', 'info', '已清空本地任务历史台账')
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

function statusTone(status: TaskHistoryRecord['status']): 'success' | 'destructive' | 'warning' {
  if (status === 'success') return 'success'
  if (status === 'error') return 'destructive'
  return 'warning'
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
      class="fixed inset-0 z-50 flex items-center justify-center bg-[var(--foreground)]/25 p-4 backdrop-blur-xs"
      @click.self="emit('close')"
    >
      <div
        class="flex max-h-[82vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl"
      >
        <div
          class="flex items-center justify-between border-b border-[var(--border)]/80 px-5 py-3.5"
        >
          <div class="flex items-center gap-2 text-sm font-semibold text-[var(--foreground)]">
            <ClipboardList class="h-4 w-4 text-[var(--primary)]" />
            <span>任务执行历史（本地 JSONL 台账）</span>
          </div>
          <div class="flex items-center gap-2">
            <UiButton v-if="records.length > 0" size="sm" variant="ghost" @click="handleClear">
              <Trash2 class="h-3.5 w-3.5" /> 清空
            </UiButton>
            <button
              type="button"
              class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              aria-label="关闭历史窗口"
              @click="emit('close')"
            >
              <X class="h-4 w-4" />
            </button>
          </div>
        </div>

        <div class="flex-1 overflow-y-auto p-4">
          <div v-if="loading" class="py-10 text-center text-xs text-[var(--muted-foreground)]">
            正在读取本地历史记录…
          </div>
          <div
            v-else-if="records.length === 0"
            class="py-12 text-center text-xs text-[var(--muted-foreground)]"
          >
            暂无任务记录。执行任意预检、验签、转码、对账或造数任务后，将自动保存在本机
            <code class="font-mono">~/.ottok/history.jsonl</code>。
          </div>
          <div v-else class="flex flex-col gap-2">
            <div
              v-for="item in records"
              :key="item.id"
              class="rounded-xl border border-[var(--border)]/80 bg-[var(--canvas)]/60 p-3 text-xs"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <UiBadge :tone="statusTone(item.status)">{{ statusLabel(item.status) }}</UiBadge>
                  <UiBadge tone="neutral">{{ MODULE_LABELS[item.module] || item.module }}</UiBadge>
                  <span class="font-medium text-[var(--foreground)]">{{ item.label }}</span>
                </div>
                <div class="font-mono tabular text-[11px] text-[var(--muted-foreground)]">
                  {{ formatTime(item.timestampMs) }} · {{ item.durationMs }} ms
                </div>
              </div>
              <p v-if="item.summary" class="mt-1.5 text-[var(--muted-foreground)]">
                {{ item.summary }}
              </p>
              <div class="mt-2 flex flex-wrap items-center gap-2">
                <button
                  v-if="item.inputPath"
                  type="button"
                  class="inline-flex cursor-pointer items-center gap-1 rounded-md border border-[var(--border)] bg-[var(--card)] px-2 py-0.5 text-[11px] text-[var(--foreground)] transition hover:bg-[var(--muted)]"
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
                  <FolderOpen class="h-3 w-3 text-[var(--primary)]" />
                  重开输入文件
                </button>
                <button
                  v-if="item.outputPath"
                  type="button"
                  class="inline-flex cursor-pointer items-center gap-1 rounded-md border border-[var(--primary)]/35 bg-[var(--primary)]/10 px-2 py-0.5 text-[11px] text-[var(--primary)] transition hover:opacity-85"
                  :title="item.outputPath"
                  @click="item.outputPath && emit('revealPath', item.outputPath)"
                >
                  <ExternalLink class="h-3 w-3" />
                  打开输出位置
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>
