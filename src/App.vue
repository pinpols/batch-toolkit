<script setup lang="ts">
import { computed, onErrorCaptured, onMounted, onUnmounted, ref, watch } from 'vue'
import { AlertCircle, CheckCircle2, ExternalLink, Sparkles, Upload, X } from 'lucide-vue-next'

import CommandPalette from '@/components/CommandPalette.vue'
import EmptyWorkbenchState from '@/components/EmptyWorkbenchState.vue'
import ExplorePanel from '@/components/ExplorePanel.vue'
import InspectPanel from '@/components/InspectPanel.vue'
import MaskMockPanel from '@/components/MaskMockPanel.vue'
import QuickTipsModal from '@/components/QuickTipsModal.vue'
import RecipePanel from '@/components/RecipePanel.vue'
import ReconcilePanel from '@/components/ReconcilePanel.vue'
import SidecarPanel from '@/components/SidecarPanel.vue'
import TaskProgressBar from '@/components/TaskProgressBar.vue'
import TransformPanel from '@/components/TransformPanel.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import WorkbenchSidebar from '@/components/WorkbenchSidebar.vue'
import WorkbenchTopbar from '@/components/WorkbenchTopbar.vue'
import { useTaskQueue } from '@/composables/useTaskQueue'
import { useTheme } from '@/composables/useTheme'
import { extractOutputPath, MODULE_ORDER, useWorkbenchPrefs } from '@/composables/useWorkbenchPrefs'
import {
  cancelTask,
  listenFileDrop,
  pickLocalFile,
  revealInFolder,
  sniffFile,
  takeInitialLaunchFile,
} from '@/lib/ipc'
import type { FileSniffResult, TaskProgress, WorkbenchModule } from '@/types/toolkit'

const MODULE_TITLES: Record<WorkbenchModule, string> = {
  inspect: '文件预检',
  sidecar: '清单验签',
  explore: '浏览检索',
  transform: '清洗转码',
  reconcile: '离线对账',
  maskMock: '脱敏造数',
  recipe: '流程编排',
}

const { isDark, setThemeMode } = useTheme()
const {
  runningTasks,
  runningModules,
  hasRunningTasks,
  isModuleBusy,
  startTask,
  updateProgress,
  endTask,
} = useTaskQueue()

const { activeModule, sidebarOpen, recentFiles, recordRecentFile, clearRecentFiles } =
  useWorkbenchPrefs()
// 惰性挂载 + 保活已访问面板：切页不销毁组件，后台任务可继续运行且不丢结果
const visitedModules = ref<Set<WorkbenchModule>>(new Set([activeModule.value]))
const paletteOpen = ref(false)
const tipsOpen = ref(false)
const filePath = ref('')
const sniff = ref<FileSniffResult | null>(null)
const isDragging = ref(false)
const jumpTargetLine = ref<number | null>(null)
const fatalError = ref<string | null>(null)

const notice = ref<{
  kind: 'info' | 'error'
  message: string
  targetModule?: WorkbenchModule
  revealPath?: string
} | null>(null)
let noticeTimer: number | null = null
let unlistenDrop: (() => void) | null = null

const detectedDelimiter = computed(() => sniff.value?.suggestedDelimiter ?? ',')

watch(activeModule, (mod) => {
  if (!visitedModules.value.has(mod)) {
    visitedModules.value = new Set([...visitedModules.value, mod])
  }
})
const activeTitle = computed(() => MODULE_TITLES[activeModule.value])
const showEmptyGuide = computed(
  () =>
    !filePath.value &&
    (activeModule.value === 'inspect' ||
      activeModule.value === 'explore' ||
      activeModule.value === 'reconcile'),
)
const showNeedsFileHint = computed(
  () =>
    !filePath.value &&
    !showEmptyGuide.value &&
    (activeModule.value === 'sidecar' || activeModule.value === 'transform'),
)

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

function handleNotify(kind: 'info' | 'error', message: string, targetModule?: WorkbenchModule) {
  const revealPath = kind === 'info' ? extractOutputPath(message) : undefined
  notice.value = { kind, message, targetModule, revealPath }
  scheduleNoticeAutoDismiss()
}

async function handleRevealPath(path: string) {
  try {
    await revealInFolder(path)
  } catch (e) {
    handleNotify('error', String(e))
  }
}

async function applyFilePath(nextPath: string) {
  filePath.value = nextPath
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
        handleNotify(
          'info',
          `智能嗅探到 .chk 文件，已自动关联同目录数据文件：${res.pairedDataPath}`,
        )
      }
    }
  } catch (e) {
    sniff.value = null
    handleNotify('error', String(e))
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

function handleTaskStart(module: WorkbenchModule, taskId: string, label: string) {
  startTask(module, taskId, label)
  notice.value = null
}

function handleTaskProgress(module: WorkbenchModule, progress: TaskProgress) {
  updateProgress(module, progress)
}

function handleTaskEnd(module: WorkbenchModule) {
  const finished = endTask(module)
  if (finished && activeModule.value !== module) {
    handleNotify('info', `「${MODULE_TITLES[module]}」${finished.label}已完成`, module)
  }
}

async function handleCancelTask(taskId: string) {
  await cancelTask(taskId)
}

function handleJumpToLine(lineNumber: number) {
  jumpTargetLine.value = lineNumber
  activeModule.value = 'explore'
}

function handleGlobalKeydown(event: KeyboardEvent) {
  const meta = event.metaKey || event.ctrlKey
  const target = event.target as HTMLElement | null
  const inInput =
    target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA' || target?.tagName === 'SELECT'

  if (event.key === 'Escape') {
    if (tipsOpen.value) {
      tipsOpen.value = false
      return
    }
    if (notice.value) {
      clearNoticeTimer()
      notice.value = null
      return
    }
  }

  if (!meta) return
  const key = event.key.toLowerCase()
  if (key === 'k') {
    event.preventDefault()
    paletteOpen.value = !paletteOpen.value
  } else if (key === 'o') {
    event.preventDefault()
    void handlePickFile()
  } else if (key === '\\' || (key === 'b' && !inInput)) {
    event.preventDefault()
    sidebarOpen.value = !sidebarOpen.value
  } else if (event.shiftKey && key === 'd') {
    event.preventDefault()
    setThemeMode(isDark.value ? 'light' : 'dark')
  } else if (!event.shiftKey && key >= '1' && key <= '7') {
    const mod = MODULE_ORDER[Number(key) - 1]
    if (mod) {
      event.preventDefault()
      activeModule.value = mod
    }
  }
}

onErrorCaptured((err) => {
  fatalError.value = err instanceof Error ? err.message : String(err)
  return false
})

onMounted(async () => {
  window.addEventListener('keydown', handleGlobalKeydown)
  const initialFile = await takeInitialLaunchFile()
  if (initialFile) {
    void applyFilePath(initialFile)
  }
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
  clearNoticeTimer()
  window.removeEventListener('keydown', handleGlobalKeydown)
  unlistenDrop?.()
})
</script>

<template>
  <div
    class="flex h-screen select-none flex-col overflow-hidden bg-[var(--shell)] text-[var(--foreground)]"
  >
    <WorkbenchTopbar
      :sidebar-open="sidebarOpen"
      :active-title="activeTitle"
      :file-path="filePath"
      :sniff="sniff"
      :busy="false"
      :recent-files="recentFiles"
      @toggle-sidebar="sidebarOpen = !sidebarOpen"
      @pick-file="handlePickFile"
      @select-recent="applyFilePath"
      @clear-recent="clearRecentFiles"
      @clear-file="clearFile"
      @open-palette="paletteOpen = true"
      @open-tips="tipsOpen = true"
      @reveal-file="handleRevealPath"
      @notify="handleNotify"
    />

    <QuickTipsModal :open="tipsOpen" @close="tipsOpen = false" />

    <CommandPalette
      :open="paletteOpen"
      :is-dark="isDark"
      :recent-files="recentFiles"
      @close="paletteOpen = false"
      @select-module="activeModule = $event"
      @pick-file="handlePickFile"
      @select-recent="applyFilePath"
      @toggle-sidebar="sidebarOpen = !sidebarOpen"
      @toggle-theme="setThemeMode(isDark ? 'light' : 'dark')"
    />

    <!-- 主体区：左侧克制导航 + 右侧内嵌圆角画布（统一单一布局） -->
    <div class="flex min-h-0 flex-1 overflow-hidden">
      <WorkbenchSidebar
        v-if="sidebarOpen"
        :active-module="activeModule"
        :running-modules="runningModules"
        @select="activeModule = $event"
      />

      <main
        class="relative mb-2 mr-2 flex min-h-0 min-w-0 flex-1 select-text flex-col overflow-hidden rounded-[10px] border bg-[var(--canvas)] transition duration-150"
        :class="[
          sidebarOpen ? 'ml-0' : 'ml-2',
          isDragging ? 'border-dashed border-[var(--primary)]' : 'border-[var(--border)]',
        ]"
      >
        <!-- 全画布拖放毛玻璃引导浮层 -->
        <Transition name="overlay-fade">
          <div
            v-if="isDragging"
            class="pointer-events-none absolute inset-0 z-20 flex items-center justify-center bg-[var(--canvas)]/80 backdrop-blur-xs"
          >
            <div
              class="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-[var(--primary)]/70 bg-[var(--card)]/95 px-8 py-6 text-center shadow-lg"
            >
              <span
                class="inline-flex h-10 w-10 items-center justify-center rounded-xl bg-[var(--primary)]/14 text-[var(--primary)]"
              >
                <Upload class="h-5 w-5" />
              </span>
              <div class="text-sm font-semibold text-[var(--foreground)]">松手打开文件</div>
              <div class="text-xs text-[var(--muted-foreground)]">
                自动识别文件格式，全程本地处理、不上传数据
              </div>
            </div>
          </div>
        </Transition>

        <div
          v-if="sniff"
          class="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-[var(--border)]/70 px-5 py-2 text-[11px]"
        >
          <span class="inline-flex items-center gap-1 text-[var(--muted-foreground)]">
            <Sparkles class="h-3 w-3 text-[var(--primary)]" /> 已识别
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
            发现配套 .chk，去核验 →
          </button>
        </div>

        <div class="flex min-h-0 flex-1 flex-col overflow-y-auto px-6 py-5">
          <div class="mx-auto flex min-h-0 w-full max-w-6xl flex-1 flex-col gap-4">
            <div
              v-if="showNeedsFileHint"
              class="flex shrink-0 items-center justify-between gap-3 rounded-xl border border-[var(--border)]/80 bg-[var(--card)]/75 px-4 py-2.5 text-xs text-[var(--muted-foreground)]"
            >
              <span>
                还没有选择文件：把文件拖进窗口，或按 <kbd class="font-mono">⌘O</kbd> 选择
              </span>
              <button
                type="button"
                class="cursor-pointer rounded-lg border border-[var(--primary)]/40 bg-[var(--primary)]/12 px-2.5 py-1 text-[11px] font-medium text-[var(--primary)] transition hover:bg-[var(--primary)]/20"
                @click="handlePickFile"
              >
                选择文件
              </button>
            </div>
            <div
              v-if="fatalError"
              class="flex items-center justify-between gap-3 rounded-xl border border-[var(--destructive)]/40 bg-[var(--destructive)]/10 px-4 py-3 text-xs text-[var(--destructive)]"
            >
              <span class="truncate">界面发生意外异常：{{ fatalError }}</span>
              <button
                type="button"
                class="shrink-0 cursor-pointer rounded-lg border border-[var(--destructive)]/40 px-2.5 py-1 text-[11px] font-medium transition hover:bg-[var(--destructive)]/15"
                @click="fatalError = null"
              >
                忽略并恢复
              </button>
            </div>
            <div v-if="hasRunningTasks" class="flex shrink-0 flex-col gap-2">
              <TaskProgressBar
                v-for="task in runningTasks"
                :key="task.id"
                :label="task.label"
                :module-title="MODULE_TITLES[task.module]"
                :is-current-module="activeModule === task.module"
                :progress="task.progress"
                @jump="activeModule = task.module"
                @cancel="handleCancelTask(task.id)"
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
                @mouseenter="clearNoticeTimer"
                @mouseleave="scheduleNoticeAutoDismiss"
              >
                <div class="flex min-w-0 items-center gap-2">
                  <AlertCircle v-if="notice.kind === 'error'" class="h-3.5 w-3.5 shrink-0" />
                  <CheckCircle2 v-else class="h-3.5 w-3.5 shrink-0" />
                  <span class="truncate">{{ notice.message }}</span>
                  <button
                    v-if="notice.revealPath"
                    type="button"
                    class="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-md bg-[var(--primary)]/14 px-2 py-0.5 text-[11px] font-medium text-[var(--primary)] transition hover:opacity-85"
                    @click="notice?.revealPath && handleRevealPath(notice.revealPath)"
                  >
                    <ExternalLink class="h-3 w-3" /> 打开位置
                  </button>
                  <button
                    v-if="notice.targetModule && notice.targetModule !== activeModule"
                    type="button"
                    class="shrink-0 cursor-pointer rounded-md bg-[var(--primary)]/14 px-2 py-0.5 text-[11px] font-medium text-[var(--primary)] transition hover:opacity-85"
                    @click="
                      () => {
                        if (notice?.targetModule) activeModule = notice.targetModule
                        notice = null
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
                  @click="notice = null"
                >
                  <X class="h-3 w-3" />
                </button>
              </div>
            </Transition>

            <div class="flex min-h-0 flex-1 flex-col gap-4">
              <EmptyWorkbenchState
                v-if="showEmptyGuide"
                :dragging="isDragging"
                @pick-file="handlePickFile"
                @go-mock="activeModule = 'maskMock'"
              />
              <InspectPanel
                v-if="visitedModules.has('inspect')"
                v-show="!showEmptyGuide && activeModule === 'inspect'"
                :file-path="filePath"
                :sniff="sniff"
                :busy="isModuleBusy('inspect')"
                @task-start="(id, label) => handleTaskStart('inspect', id, label)"
                @task-progress="(p) => handleTaskProgress('inspect', p)"
                @task-end="handleTaskEnd('inspect')"
                @jump-to-line="handleJumpToLine"
                @notify="(k, m) => handleNotify(k, m, 'inspect')"
              />
              <SidecarPanel
                v-if="visitedModules.has('sidecar')"
                v-show="!showEmptyGuide && activeModule === 'sidecar'"
                :file-path="filePath"
                :busy="isModuleBusy('sidecar')"
                @task-start="(id, label) => handleTaskStart('sidecar', id, label)"
                @task-progress="(p) => handleTaskProgress('sidecar', p)"
                @task-end="handleTaskEnd('sidecar')"
                @notify="(k, m) => handleNotify(k, m, 'sidecar')"
              />
              <ExplorePanel
                v-if="visitedModules.has('explore')"
                v-show="!showEmptyGuide && activeModule === 'explore'"
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :highlight-line="jumpTargetLine"
                :busy="isModuleBusy('explore')"
                @task-start="(id, label) => handleTaskStart('explore', id, label)"
                @task-progress="(p) => handleTaskProgress('explore', p)"
                @task-end="handleTaskEnd('explore')"
                @notify="(k, m) => handleNotify(k, m, 'explore')"
              />
              <TransformPanel
                v-if="visitedModules.has('transform')"
                v-show="!showEmptyGuide && activeModule === 'transform'"
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :busy="isModuleBusy('transform')"
                @task-start="(id, label) => handleTaskStart('transform', id, label)"
                @task-progress="(p) => handleTaskProgress('transform', p)"
                @task-end="handleTaskEnd('transform')"
                @notify="(k, m) => handleNotify(k, m, 'transform')"
              />
              <ReconcilePanel
                v-if="visitedModules.has('reconcile')"
                v-show="!showEmptyGuide && activeModule === 'reconcile'"
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :busy="isModuleBusy('reconcile')"
                @task-start="(id, label) => handleTaskStart('reconcile', id, label)"
                @task-progress="(p) => handleTaskProgress('reconcile', p)"
                @task-end="handleTaskEnd('reconcile')"
                @notify="(k, m) => handleNotify(k, m, 'reconcile')"
              />
              <MaskMockPanel
                v-if="visitedModules.has('maskMock')"
                v-show="!showEmptyGuide && activeModule === 'maskMock'"
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :busy="isModuleBusy('maskMock')"
                @task-start="(id, label) => handleTaskStart('maskMock', id, label)"
                @task-progress="(p) => handleTaskProgress('maskMock', p)"
                @task-end="handleTaskEnd('maskMock')"
                @notify="(k, m) => handleNotify(k, m, 'maskMock')"
              />
              <RecipePanel
                v-if="visitedModules.has('recipe')"
                v-show="!showEmptyGuide && activeModule === 'recipe'"
                :file-path="filePath"
                :delimiter="detectedDelimiter"
                :busy="isModuleBusy('recipe')"
                @task-start="(id, label) => handleTaskStart('recipe', id, label)"
                @task-progress="(p) => handleTaskProgress('recipe', p)"
                @task-end="handleTaskEnd('recipe')"
                @notify="(k, m) => handleNotify(k, m, 'recipe')"
              />
            </div>
          </div>
        </div>
      </main>
    </div>
  </div>
</template>
