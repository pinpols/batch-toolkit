<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { FolderOpen, Sparkles } from 'lucide-vue-next'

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
  <div class="flex min-h-screen bg-[var(--background)] text-[var(--foreground)]">
    <WorkbenchSidebar :active-module="activeModule" @select="activeModule = $event" />

    <main class="flex min-w-0 flex-1 flex-col gap-4 p-5">
      <section
        class="rounded-xl border bg-[var(--card)] p-3.5 transition"
        :class="
          isDragging
            ? 'border-dashed border-[var(--primary)] bg-[var(--primary)]/5'
            : 'border-[var(--border)]'
        "
      >
        <div class="flex flex-wrap items-center gap-2.5">
          <UiButton variant="primary" :disabled="busy" @click="handlePickFile">
            <FolderOpen class="h-3.5 w-3.5" /> 选择本地文件
          </UiButton>
          <input
            v-model="filePath"
            class="min-w-64 flex-1 rounded-lg border border-[var(--border)] bg-transparent px-3 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="拖入任意本地大文件至此窗口，或粘贴绝对路径后按回车嗅探"
            @keyup.enter="filePath.trim() && applyFilePath(filePath.trim())"
          />
        </div>

        <div v-if="sniff" class="mt-2.5 flex flex-wrap items-center gap-2 text-[11px]">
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
            class="rounded-md bg-[var(--success)]/12 px-2 py-0.5 text-[11px] font-medium text-[var(--success)] hover:opacity-85"
            @click="activeModule = 'sidecar'"
          >
            检测到同目录 .chk，点击去验签 →
          </button>
        </div>
      </section>

      <TaskProgressBar
        v-if="busy"
        :label="activeTaskLabel"
        :progress="activeProgress"
        @cancel="handleCancelTask"
      />

      <p
        v-if="notice"
        class="rounded-lg px-3.5 py-2 text-xs"
        :class="
          notice.kind === 'error'
            ? 'bg-[var(--destructive)]/12 text-[var(--destructive)]'
            : 'bg-[var(--primary)]/12 text-[var(--primary)]'
        "
      >
        {{ notice.message }}
      </p>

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
    </main>
  </div>
</template>
