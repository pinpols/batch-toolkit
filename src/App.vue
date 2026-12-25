<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { FolderOpen, History, PanelLeft, Sparkles, X } from 'lucide-vue-next'

import EmptyWorkbenchState from '@/components/EmptyWorkbenchState.vue'
import ExplorePanel from '@/components/ExplorePanel.vue'
import InspectPanel from '@/components/InspectPanel.vue'
import MaskMockPanel from '@/components/MaskMockPanel.vue'
import RecipePanel from '@/components/RecipePanel.vue'
import ReconcilePanel from '@/components/ReconcilePanel.vue'
import SidecarPanel from '@/components/SidecarPanel.vue'
import TaskProgressBar from '@/components/TaskProgressBar.vue'
import TransformPanel from '@/components/TransformPanel.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import WorkbenchSidebar from '@/components/WorkbenchSidebar.vue'
import { formatBytes } from '@/lib/format'
import { cancelTask, listenFileDrop, pickLocalFile, sniffFile } from '@/lib/ipc'
import type { FileSniffResult, TaskProgress, WorkbenchModule } from '@/types/toolkit'

const RECENT_STORAGE_KEY = 'ottok.recentFiles'

const MODULE_TITLES: Record<WorkbenchModule, string> = {
  inspect: '文件预检',
  sidecar: '.chk 验签',
  explore: '浏览与检索',
  transform: '清洗与转码',
  reconcile: '离线对账',
  maskMock: '脱敏与造数',
  recipe: '离线流水线',
}

const activeModule = ref<WorkbenchModule>('inspect')
const sidebarOpen = ref(true)
const filePath = ref('')
const sniff = ref<FileSniffResult | null>(null)
const isDragging = ref(false)
const jumpTargetLine = ref<number | null>(null)
const recentFiles = ref<string[]>(loadRecentFiles())
const recentMenuOpen = ref(false)

function loadRecentFiles(): string[] {
  try {
    const raw = window.localStorage.getItem(RECENT_STORAGE_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw) as unknown
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : []
  } catch {
    return []
  }
}

function recordRecentFile(path: string) {
  const next = [path, ...recentFiles.value.filter((p) => p !== path)].slice(0, 8)
  recentFiles.value = next
  try {
    window.localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(next))
  } catch {
    // 忽略受限环境存储异常
  }
}

const activeTaskId = ref<string | null>(null)
const activeTaskLabel = ref('')
const activeProgress = ref<TaskProgress | null>(null)
const notice = ref<{ kind: 'info' | 'error'; message: string } | null>(null)

const busy = computed(() => activeTaskId.value !== null)
const detectedDelimiter = computed(() => sniff.value?.suggestedDelimiter ?? ',')
const activeTitle = computed(() => MODULE_TITLES[activeModule.value])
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
  recentMenuOpen.value = false
  notice.value = null
  recordRecentFile(nextPath)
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
    class="flex h-screen select-none flex-col overflow-hidden bg-[var(--shell)] text-[var(--foreground)]"
  >
    <!-- 统一 macOS 原生一体式顶栏：内容区 28px 居中对齐 y=14px 红绿灯中轴，底留 8px 与右侧画布外边距等距 -->
    <header data-tauri-drag-region class="flex h-9 shrink-0 items-start">
      <div
        data-tauri-drag-region
        class="flex h-7 shrink-0 items-center gap-1 pl-[76px] pr-2"
        :class="sidebarOpen ? 'w-52' : 'w-auto'"
      >
        <button
          type="button"
          class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :title="sidebarOpen ? '收起侧栏' : '展开侧栏'"
          :aria-label="sidebarOpen ? '收起侧栏' : '展开侧栏'"
          @click="sidebarOpen = !sidebarOpen"
        >
          <PanelLeft class="h-4 w-4" />
        </button>

        <button
          type="button"
          :disabled="busy"
          class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] active:scale-95 disabled:pointer-events-none disabled:opacity-45 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          title="打开本地文件"
          aria-label="打开本地文件"
          @click="handlePickFile"
        >
          <FolderOpen class="h-4 w-4" />
        </button>

        <div v-if="recentFiles.length > 0" class="relative">
          <button
            type="button"
            :disabled="busy"
            class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] active:scale-95 disabled:pointer-events-none disabled:opacity-45 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            title="最近打开的文件"
            aria-label="最近打开的文件"
            @click="recentMenuOpen = !recentMenuOpen"
          >
            <History class="h-4 w-4" />
          </button>
          <div
            v-if="recentMenuOpen"
            class="absolute left-0 top-8 z-30 w-72 rounded-xl border border-[var(--border)] bg-[var(--card)] p-1.5 shadow-lg"
          >
            <div class="px-2 py-1 text-[11px] font-medium text-[var(--muted-foreground)]">
              最近打开的文件
            </div>
            <button
              v-for="item in recentFiles"
              :key="item"
              type="button"
              class="flex w-full cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 text-left font-mono text-[11px] text-[var(--foreground)] transition hover:bg-[var(--muted)]"
              :title="item"
              @click="applyFilePath(item)"
            >
              <span class="truncate">{{ item.split(/[\\/]/).pop() || item }}</span>
            </button>
          </div>
        </div>
      </div>

      <div
        data-tauri-drag-region
        class="flex h-7 min-w-0 flex-1 items-center justify-between gap-3 pr-3"
        :class="sidebarOpen ? 'pl-0.5' : 'pl-2'"
      >
        <div
          data-tauri-drag-region
          class="flex min-w-0 items-center gap-1.5 text-xs leading-none text-[var(--muted-foreground)]"
        >
          <span class="font-medium text-[var(--foreground)]">OttoK</span>
          <span>/</span>
          <span class="truncate text-[var(--foreground)]">{{ activeTitle }}</span>
        </div>

        <div class="flex min-w-0 items-center gap-2">
          <div
            v-if="filePath"
            class="flex max-w-md items-center gap-1.5 rounded-md border border-[var(--border)] bg-[var(--card)] px-2.5 py-0.5 text-[11px]"
          >
            <FolderOpen class="h-3 w-3 shrink-0 text-[var(--primary)]" />
            <span class="truncate font-mono text-[var(--foreground)]" :title="filePath">
              {{ sniff?.fileName || filePath }}
            </span>
            <span v-if="sniff" class="shrink-0 font-mono tabular text-[var(--muted-foreground)]">
              {{ formatBytes(sniff.byteSize) }}
            </span>
            <button
              v-if="!busy"
              type="button"
              class="ml-0.5 inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              title="关闭当前文件"
              @click="clearFile"
            >
              <X class="h-3 w-3" />
            </button>
          </div>
        </div>
      </div>
    </header>

    <!-- 主体区：左侧克制导航 + 右侧内嵌圆角画布（统一单一布局） -->
    <div class="flex min-h-0 flex-1 overflow-hidden">
      <WorkbenchSidebar
        v-if="sidebarOpen"
        :active-module="activeModule"
        @select="activeModule = $event"
      />

      <main
        class="mb-2 mr-2 flex min-h-0 min-w-0 flex-1 select-text flex-col overflow-hidden rounded-[10px] border bg-[var(--canvas)] transition duration-150"
        :class="[
          sidebarOpen ? 'ml-0' : 'ml-2',
          isDragging ? 'border-dashed border-[var(--primary)]' : 'border-[var(--border)]',
        ]"
      >
        <div
          v-if="sniff"
          class="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-[var(--border)]/70 px-5 py-2 text-[11px]"
        >
          <span class="inline-flex items-center gap-1 text-[var(--muted-foreground)]">
            <Sparkles class="h-3 w-3 text-[var(--primary)]" /> 嗅探
          </span>
          <UiBadge :tone="sniff.lineEnding === 'MIXED' ? 'warning' : 'neutral'">
            {{ sniff.lineEnding }}
          </UiBadge>
          <UiBadge v-if="sniff.hasUtf8Bom" tone="warning">UTF-8 BOM</UiBadge>
          <UiBadge v-if="sniff.suggestedDelimiter" tone="primary">
            分隔符 "{{ sniff.suggestedDelimiter === '\t' ? '\\t' : sniff.suggestedDelimiter }}" · 约
            {{ sniff.estimatedColumns }} 列
          </UiBadge>
          <UiBadge v-else-if="sniff.suggestedFixedByteWidth" tone="primary">
            定长 {{ sniff.suggestedFixedByteWidth }} B
          </UiBadge>
          <button
            v-if="sniff.pairedChkPath && activeModule !== 'sidecar'"
            type="button"
            class="cursor-pointer rounded-md bg-[var(--success)]/12 px-2 py-0.5 text-[11px] font-medium text-[var(--success)] transition hover:opacity-85"
            @click="activeModule = 'sidecar'"
          >
            同目录存在 .chk，去验签 →
          </button>
        </div>

        <div class="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-5">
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
                  v-else-if="activeModule === 'maskMock'"
                  :file-path="filePath"
                  :delimiter="detectedDelimiter"
                  :busy="busy"
                  @task-start="handleTaskStart"
                  @task-progress="handleTaskProgress"
                  @task-end="handleTaskEnd"
                  @notify="handleNotify"
                />
                <RecipePanel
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
        </div>
      </main>
    </div>
  </div>
</template>
