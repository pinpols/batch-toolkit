<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { FolderOpen, Sparkles, X } from 'lucide-vue-next'

import EmptyWorkbenchState from '@/components/EmptyWorkbenchState.vue'
import ExplorePanel from '@/components/ExplorePanel.vue'
import InspectPanel from '@/components/InspectPanel.vue'
import MaskMockPanel from '@/components/MaskMockPanel.vue'
import ReconcilePanel from '@/components/ReconcilePanel.vue'
import SidecarPanel from '@/components/SidecarPanel.vue'
import TaskProgressBar from '@/components/TaskProgressBar.vue'
import TransformPanel from '@/components/TransformPanel.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import WorkbenchSidebar from '@/components/WorkbenchSidebar.vue'
import { formatBytes } from '@/lib/format'
import { cancelTask, listenFileDrop, pickLocalFile, sniffFile } from '@/lib/ipc'
import type { FileSniffResult, TaskProgress, WorkbenchModule } from '@/types/toolkit'

const activeModule = ref<WorkbenchModule>('inspect')
const filePath = ref('')
const sniff = ref<FileSniffResult | null>(null)
const isDragging = ref(false)
const jumpTargetLine = ref<number | null>(null)

const activeTaskId = ref<string | null>(null)
const activeTaskLabel = ref('')
const activeProgress = ref<TaskProgress | null>(null)
const notice = ref<{ kind: 'info' | 'error'; message: string } | null>(null)

const busy = computed(() => activeTaskId.value !== null)
const detectedDelimiter = computed(() => sniff.value?.suggestedDelimiter ?? ',')
const showEmptyGuide = computed(
  () =>
    !filePath.value &&
    (activeModule.value === 'inspect' ||
      activeModule.value === 'explore' ||
      activeModule.value === 'reconcile'),
)

let unlistenDrop: (() => void) | null = null

async function applyFilePath(nextPath: string) {
  filePath.value = nextPath
  notice.value = null
  try {
    const res = await sniffFile(nextPath)
    sniff.value = res
    // 借鉴 DevToys Smart Detection：拖入 .chk 时自动切至验签并关联配对数据文件
    if (res.isChkFile) {
      activeModule.value = 'sidecar'
      if (res.pairedDataPath) {
        filePath.value = res.pairedDataPath
        notice.value = {
          kind: 'info',
          message: `智能嗅探到 .chk 文件，已自动关联同目录数据文件：${res.pairedDataPath}`,
        }
      }
    }
  } catch (e) {
    sniff.value = null
    notice.value = { kind: 'error', message: String(e) }
  }
}

async function handlePickFile() {
  const selected = await pickLocalFile()
  if (selected) {
    await applyFilePath(selected)
  }
}

function clearFile() {
  filePath.value = ''
  sniff.value = null
  notice.value = null
  jumpTargetLine.value = null
}

function handleTaskStart(taskId: string, label: string) {
  activeTaskId.value = taskId
  activeTaskLabel.value = label
  activeProgress.value = null
  notice.value = null
}

function handleTaskProgress(progress: TaskProgress) {
  activeProgress.value = progress
}

function handleTaskEnd() {
  activeTaskId.value = null
  activeTaskLabel.value = ''
  activeProgress.value = null
}

async function handleCancelTask() {
  if (!activeTaskId.value) return
  await cancelTask(activeTaskId.value)
}

function handleJumpToLine(lineNumber: number) {
  jumpTargetLine.value = lineNumber
  activeModule.value = 'explore'
}

function handleNotify(kind: 'info' | 'error', message: string) {
  notice.value = { kind, message }
}

onMounted(async () => {
  unlistenDrop = await listenFileDrop(
    (paths) => {
      if (paths[0]) {
        void applyFilePath(paths[0])
      }
    },
    (hovering) => {
      isDragging.value = hovering
    },
  )
})

onUnmounted(() => {
  unlistenDrop?.()
})
</script>

<template>
  <div
    class="flex h-screen select-none overflow-hidden bg-[var(--background)] text-[var(--foreground)]"
  >
    <WorkbenchSidebar :active-module="activeModule" @select="activeModule = $event" />

    <div class="flex min-w-0 flex-1 flex-col overflow-hidden">
      <header
        class="shrink-0 border-b px-5 py-3 transition duration-150"
        :class="
          isDragging
            ? 'border-dashed border-[var(--primary)] bg-[var(--primary)]/8'
            : 'border-[var(--border)] bg-[var(--card)]/90'
        "
      >
        <div class="flex flex-wrap items-center gap-2">
          <UiButton
            :variant="filePath ? 'secondary' : 'primary'"
            :disabled="busy"
            @click="handlePickFile"
          >
            <FolderOpen class="h-3.5 w-3.5" /> {{ filePath ? '更换文件' : '选择本地文件' }}
          </UiButton>
          <div class="relative flex min-w-64 flex-1 items-center">
            <input
              v-model="filePath"
              class="w-full select-text rounded-lg border border-[var(--border)] bg-[var(--background)] px-3 py-1.5 pr-8 font-mono text-xs text-[var(--foreground)] transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
              placeholder="拖入本地大文件，或粘贴绝对路径后按回车嗅探"
              @keyup.enter="filePath.trim() && applyFilePath(filePath.trim())"
            />
            <button
              v-if="filePath && !busy"
              type="button"
              class="absolute right-2 inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              title="清除当前文件"
              @click="clearFile"
            >
              <X class="h-3 w-3" />
            </button>
          </div>
        </div>

        <div v-if="sniff" class="mt-2 flex flex-wrap items-center gap-1.5 text-[11px]">
          <span class="inline-flex items-center gap-1 text-[var(--muted-foreground)]">
            <Sparkles class="h-3 w-3 text-[var(--primary)]" /> 智能嗅探：
          </span>
          <UiBadge tone="neutral">{{ formatBytes(sniff.byteSize) }}</UiBadge>
          <UiBadge :tone="sniff.lineEnding === 'MIXED' ? 'warning' : 'neutral'">
            {{ sniff.lineEnding }}
          </UiBadge>
          <UiBadge v-if="sniff.hasUtf8Bom" tone="warning">含 UTF-8 BOM</UiBadge>
          <UiBadge v-if="sniff.suggestedDelimiter" tone="primary">
            分隔符 "{{ sniff.suggestedDelimiter === '\t' ? '\\t' : sniff.suggestedDelimiter }}" · 约
            {{ sniff.estimatedColumns }} 列
          </UiBadge>
          <UiBadge v-else-if="sniff.suggestedFixedByteWidth" tone="primary">
            疑似定长 {{ sniff.suggestedFixedByteWidth }} B
          </UiBadge>
          <button
            v-if="sniff.pairedChkPath && activeModule !== 'sidecar'"
            type="button"
            class="cursor-pointer rounded-md bg-[var(--success)]/12 px-2 py-0.5 text-[11px] font-medium text-[var(--success)] transition hover:opacity-85"
            @click="activeModule = 'sidecar'"
          >
            检测到同目录 .chk，单击去验签 →
          </button>
        </div>
      </header>

      <main class="flex min-h-0 flex-1 select-text flex-col gap-4 overflow-y-auto p-5">
        <Transition name="notice-slide">
          <TaskProgressBar
            v-if="busy"
            :label="activeTaskLabel"
            :progress="activeProgress"
            @cancel="handleCancelTask"
          />
        </Transition>

        <Transition name="notice-slide">
          <div
            v-if="notice"
            class="flex items-center justify-between gap-2 rounded-lg px-3.5 py-2 text-xs"
            :class="
              notice.kind === 'error'
                ? 'bg-[var(--destructive)]/12 text-[var(--destructive)]'
                : 'bg-[var(--primary)]/12 text-[var(--primary)]'
            "
          >
            <span>{{ notice.message }}</span>
            <button
              type="button"
              class="inline-flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded opacity-70 transition hover:opacity-100"
              title="关闭提示"
              @click="notice = null"
            >
              <X class="h-3 w-3" />
            </button>
          </div>
        </Transition>

        <Transition name="panel-fade" mode="out-in">
          <div
            :key="`${activeModule}-${showEmptyGuide}`"
            class="flex min-h-0 flex-1 flex-col gap-4"
          >
            <EmptyWorkbenchState
              v-if="showEmptyGuide"
              :dragging="isDragging"
              @pick-file="handlePickFile"
              @go-mock="activeModule = 'maskMock'"
            />
            <template v-else>
              <InspectPanel
                v-if="activeModule === 'inspect'"
                :file-path="filePath"
                :sniff="sniff"
                :busy="busy"
                @task-start="handleTaskStart"
                @task-progress="handleTaskProgress"
                @task-end="handleTaskEnd"
                @jump-to-line="handleJumpToLine"
                @notify="handleNotify"
              />
              <SidecarPanel
                v-else-if="activeModule === 'sidecar'"
                :file-path="filePath"
                :busy="busy"
                @task-start="handleTaskStart"
                @task-progress="handleTaskProgress"
                @task-end="handleTaskEnd"
                @notify="handleNotify"
              />
              <ExplorePanel
                v-else-if="activeModule === 'explore'"
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :highlight-line="jumpTargetLine"
                :busy="busy"
                @task-start="handleTaskStart"
                @task-progress="handleTaskProgress"
                @task-end="handleTaskEnd"
                @notify="handleNotify"
              />
              <TransformPanel
                v-else-if="activeModule === 'transform'"
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :busy="busy"
                @task-start="handleTaskStart"
                @task-progress="handleTaskProgress"
                @task-end="handleTaskEnd"
                @notify="handleNotify"
              />
              <ReconcilePanel
                v-else-if="activeModule === 'reconcile'"
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :busy="busy"
                @task-start="handleTaskStart"
                @task-progress="handleTaskProgress"
                @task-end="handleTaskEnd"
                @notify="handleNotify"
              />
              <MaskMockPanel
                v-else
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :busy="busy"
                @task-start="handleTaskStart"
                @task-progress="handleTaskProgress"
                @task-end="handleTaskEnd"
                @notify="handleNotify"
              />
            </template>
          </div>
        </Transition>
      </main>
    </div>
  </div>
</template>
