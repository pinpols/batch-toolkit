<script setup lang="ts">
import { computed, onErrorCaptured, onMounted, onUnmounted, ref, watch } from 'vue'
import { Sparkles, Upload } from 'lucide-vue-next'

import BatchRenamePanel from '@/components/BatchRenamePanel.vue'
import CommandPalette from '@/components/CommandPalette.vue'
import EmptyWorkbenchState from '@/components/EmptyWorkbenchState.vue'
import ExplorePanel from '@/components/ExplorePanel.vue'
import InspectPanel from '@/components/InspectPanel.vue'
import LogAnalyzerPanel from '@/components/LogAnalyzerPanel.vue'
import MaskMockPanel from '@/components/MaskMockPanel.vue'
import PlatformLinkModal from '@/components/PlatformLinkModal.vue'
import QuickTipsModal from '@/components/QuickTipsModal.vue'
import RecipePanel from '@/components/RecipePanel.vue'
import ReconcilePanel from '@/components/ReconcilePanel.vue'
import SettingsModal from '@/components/SettingsModal.vue'
import SidecarPanel from '@/components/SidecarPanel.vue'
import TaskHistoryModal from '@/components/TaskHistoryModal.vue'
import TransformPanel from '@/components/TransformPanel.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import WorkbenchSidebar from '@/components/WorkbenchSidebar.vue'
import WorkbenchStatusBanners, {
  type WorkbenchNotice,
} from '@/components/WorkbenchStatusBanners.vue'
import WorkbenchTopbar from '@/components/WorkbenchTopbar.vue'
import { useTaskQueue } from '@/composables/useTaskQueue'
import { useTheme } from '@/composables/useTheme'
import {
  extractOutputPath,
  MODULE_ORDER,
  MODULE_TITLES,
  useWorkbenchPrefs,
} from '@/composables/useWorkbenchPrefs'
import {
  appendTaskHistory,
  cancelTask,
  getPlatformStatus,
  listenFileDrop,
  pickLocalFile,
  revealInFolder,
  sniffFile,
  syncActiveTasks,
  takeInitialDeepLink,
  takeInitialLaunchFile,
  takeInterruptedTasks,
} from '@/lib/ipc'
import { getDiagnosticSummary, listenMenuAction, logFrontendEvent } from '@/lib/ipcOps'
import type {
  DeepLinkPayload,
  FileSniffResult,
  InterruptedTask,
  PlatformSessionStatus,
  TaskProgress,
  WorkbenchModule,
} from '@/types/toolkit'

const { isDark, setThemeMode } = useTheme()
const { runningTasks, runningModules, isModuleBusy, startTask, updateProgress, endTask } =
  useTaskQueue()

const { activeModule, sidebarOpen, recentFiles, recordRecentFile, clearRecentFiles } =
  useWorkbenchPrefs()
// 惰性挂载 + 保活已访问面板：切页不销毁组件，后台任务可继续运行且不丢结果
const visitedModules = ref<Set<WorkbenchModule>>(new Set([activeModule.value]))
const paletteOpen = ref(false)
const platformOpen = ref(false)
const pendingDeepLink = ref<DeepLinkPayload | null>(null)
const historyOpen = ref(false)
const tipsOpen = ref(false)
const settingsOpen = ref(false)
const platformStatus = ref<PlatformSessionStatus>({
  connected: false,
  baseUrl: null,
  username: null,
  tenantId: null,
  authorities: [],
})
const filePath = ref('')
const sniff = ref<FileSniffResult | null>(null)
const isDragging = ref(false)
const jumpTargetLine = ref<number | null>(null)
const fatalError = ref<string | null>(null)
const interruptedTasks = ref<InterruptedTask[]>([])
const lastModuleNotice = new Map<
  WorkbenchModule,
  { kind: 'info' | 'error'; message: string; revealPath?: string }
>()

const notice = ref<WorkbenchNotice | null>(null)
let noticeTimer: number | null = null
let unlistenDrop: (() => void) | null = null
let unlistenMenu: (() => void) | null = null

const detectedDelimiter = computed(() => sniff.value?.suggestedDelimiter ?? ',')

watch(activeModule, (mod) => {
  if (!visitedModules.value.has(mod)) {
    visitedModules.value = new Set([...visitedModules.value, mod])
  }
})
const activeTitle = computed(() => MODULE_TITLES[activeModule.value])
const showEmptyGuide = computed(
  () => !filePath.value && ['inspect', 'explore', 'reconcile'].includes(activeModule.value),
)
const showNeedsFileHint = computed(
  () =>
    !filePath.value &&
    !showEmptyGuide.value &&
    ['sidecar', 'transform', 'logOps'].includes(activeModule.value),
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
  if (targetModule) {
    lastModuleNotice.set(targetModule, { kind, message, revealPath })
  }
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
  if (selected) await applyFilePath(selected)
}

function clearFile() {
  filePath.value = ''
  sniff.value = null
  notice.value = null
  jumpTargetLine.value = null
}

function syncRecoverySnapshot() {
  const snapshot: InterruptedTask[] = runningTasks.value.map((t) => ({
    taskId: t.id,
    module: t.module,
    label: t.label,
    filePath: filePath.value || null,
    startedAtMs: t.startedAt,
  }))
  void syncActiveTasks(snapshot)
}

function handleTaskStart(module: WorkbenchModule, taskId: string, label: string) {
  lastModuleNotice.delete(module)
  startTask(module, taskId, label)
  notice.value = null
  syncRecoverySnapshot()
}

function handleTaskProgress(module: WorkbenchModule, progress: TaskProgress) {
  updateProgress(module, progress)
}

function handleTaskEnd(module: WorkbenchModule) {
  const finished = endTask(module)
  syncRecoverySnapshot()
  if (finished) {
    const last = lastModuleNotice.get(module)
    const isCancelled = last?.kind === 'error' && last.message.includes('取消')
    const status = isCancelled ? 'cancelled' : last?.kind === 'error' ? 'error' : 'success'
    void appendTaskHistory({
      id: finished.id,
      timestampMs: Date.now(),
      module,
      label: finished.label,
      status,
      inputPath: filePath.value || null,
      outputPath: last?.revealPath ?? null,
      durationMs: Math.max(0, Date.now() - finished.startedAt),
      summary: last?.message ?? `${finished.label}已完成`,
    })
    if (activeModule.value !== module) {
      handleNotify('info', `「${MODULE_TITLES[module]}」${finished.label}已完成`, module)
    }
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
    if (platformOpen.value) return void (platformOpen.value = false)
    if (historyOpen.value) return void (historyOpen.value = false)
    if (settingsOpen.value) return void (settingsOpen.value = false)
    if (tipsOpen.value) return void (tipsOpen.value = false)
    if (notice.value) return void (clearNoticeTimer(), (notice.value = null))
  }

  if (!meta) return
  const key = event.key.toLowerCase()
  if (key === 'k') return void (event.preventDefault(), (paletteOpen.value = !paletteOpen.value))
  if (key === 'o') return void (event.preventDefault(), void handlePickFile())
  if (key === ',') return void (event.preventDefault(), (settingsOpen.value = !settingsOpen.value))
  if (key === '\\' || (key === 'b' && !inInput))
    return void (event.preventDefault(), (sidebarOpen.value = !sidebarOpen.value))
  if (event.shiftKey && key === 'd')
    return void (event.preventDefault(), setThemeMode(isDark.value ? 'light' : 'dark'))
  if (!event.shiftKey && key >= '1' && key <= '9') {
    const mod = MODULE_ORDER[Number(key) - 1]
    if (mod) return void (event.preventDefault(), (activeModule.value = mod))
  }
}

onErrorCaptured((err) => {
  const msg = err instanceof Error ? err.message : String(err)
  fatalError.value = msg
  void logFrontendEvent('error', 'vue', msg)
  return false
})

onMounted(async () => {
  window.addEventListener('keydown', handleGlobalKeydown)
  const [initialFile, recovered, pStatus, deepLink] = await Promise.all([
    takeInitialLaunchFile(),
    takeInterruptedTasks(),
    getPlatformStatus(),
    takeInitialDeepLink(),
  ])
  platformStatus.value = pStatus
  if (deepLink) {
    pendingDeepLink.value = deepLink
    platformOpen.value = true
  }
  if (initialFile) void applyFilePath(initialFile)
  if (recovered.length > 0) interruptedTasks.value = recovered
  unlistenDrop = await listenFileDrop(
    (paths) => paths[0] && void applyFilePath(paths[0]),
    (hovering) => (isDragging.value = hovering),
  )
  unlistenMenu = await listenMenuAction({
    'open-file': () => void handlePickFile(),
    'open-tips': () => (tipsOpen.value = true),
    'open-settings': () => (settingsOpen.value = true),
    'check-update': () => (settingsOpen.value = true),
    'open-logs': () => void getDiagnosticSummary().then((d) => revealInFolder(d.logDir)),
    'command-palette': () => (paletteOpen.value = !paletteOpen.value),
    'toggle-sidebar': () => (sidebarOpen.value = !sidebarOpen.value),
    'toggle-theme': () => setThemeMode(isDark.value ? 'light' : 'dark'),
  })
})

onUnmounted(() => {
  clearNoticeTimer()
  window.removeEventListener('keydown', handleGlobalKeydown)
  unlistenDrop?.()
  unlistenMenu?.()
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
      :platform-connected="platformStatus.connected"
      :platform-user-label="
        platformStatus.username ? `${platformStatus.username}@${platformStatus.tenantId}` : ''
      "
      @toggle-sidebar="sidebarOpen = !sidebarOpen"
      @pick-file="handlePickFile"
      @select-recent="applyFilePath"
      @clear-recent="clearRecentFiles"
      @clear-file="clearFile"
      @open-palette="paletteOpen = true"
      @open-platform="platformOpen = true"
      @open-history="historyOpen = true"
      @open-settings="settingsOpen = true"
      @open-tips="tipsOpen = true"
      @reveal-file="handleRevealPath"
      @notify="handleNotify"
    />

    <PlatformLinkModal
      :open="platformOpen"
      :status="platformStatus"
      :current-file-path="filePath"
      :deep-link="pendingDeepLink"
      @close="platformOpen = false"
      @status-change="platformStatus = $event"
      @open-local-file="
        (path) => {
          void applyFilePath(path)
          activeModule = 'explore'
        }
      "
      @task-start="(id, label) => handleTaskStart('sidecar', id, label)"
      @task-progress="(p) => handleTaskProgress('sidecar', p)"
      @task-end="handleTaskEnd('sidecar')"
      @notify="(k, m) => handleNotify(k, m, 'sidecar')"
    />

    <TaskHistoryModal
      :open="historyOpen"
      @close="historyOpen = false"
      @open-file="
        (path, mod) => {
          void applyFilePath(path)
          if (mod && MODULE_ORDER.includes(mod)) activeModule = mod
        }
      "
      @reveal-path="handleRevealPath"
      @notify="handleNotify"
    />

    <SettingsModal :open="settingsOpen" @close="settingsOpen = false" />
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
            <WorkbenchStatusBanners
              :show-needs-file-hint="showNeedsFileHint"
              :interrupted-tasks="interruptedTasks"
              :fatal-error="fatalError"
              :running-tasks="runningTasks"
              :active-module="activeModule"
              :module-titles="MODULE_TITLES"
              :notice="notice"
              @pick-file="handlePickFile"
              @recover-interrupted="
                () => {
                  const first = interruptedTasks[0]
                  if (first?.filePath) void applyFilePath(first.filePath)
                  if (first && MODULE_ORDER.includes(first.module as WorkbenchModule)) {
                    activeModule = first.module as WorkbenchModule
                  }
                  interruptedTasks = []
                }
              "
              @dismiss-interrupted="interruptedTasks = []"
              @dismiss-fatal="fatalError = null"
              @jump-module="activeModule = $event"
              @cancel-task="handleCancelTask"
              @reveal-path="handleRevealPath"
              @dismiss-notice="notice = null"
              @pause-notice-timer="clearNoticeTimer"
              @resume-notice-timer="scheduleNoticeAutoDismiss"
            />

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
              <LogAnalyzerPanel
                v-if="visitedModules.has('logOps')"
                v-show="!showEmptyGuide && activeModule === 'logOps'"
                :file-path="filePath"
                :busy="isModuleBusy('logOps')"
                @task-start="(id, label) => handleTaskStart('logOps', id, label)"
                @task-progress="(p) => handleTaskProgress('logOps', p)"
                @task-end="handleTaskEnd('logOps')"
                @jump-to-line="handleJumpToLine"
                @notify="(k, m) => handleNotify(k, m, 'logOps')"
              />
              <BatchRenamePanel
                v-if="visitedModules.has('rename')"
                v-show="!showEmptyGuide && activeModule === 'rename'"
                @notify="(k, m) => handleNotify(k, m, 'rename')"
              />
            </div>
          </div>
        </div>
      </main>
    </div>
  </div>
</template>
