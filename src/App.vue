<script setup lang="ts">
import { computed, onErrorCaptured, onMounted, onUnmounted, ref, watch } from 'vue'
import { PanelLeft, Upload } from 'lucide-vue-next'

import BatchRenamePanel from '@/components/BatchRenamePanel.vue'
import CommandPalette from '@/components/CommandPalette.vue'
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
import TransformPanel from '@/components/TransformPanel.vue'
import WorkbenchRightDrawer from '@/components/WorkbenchRightDrawer.vue'
import WorkbenchSidebar from '@/components/WorkbenchSidebar.vue'
import WorkbenchStatusBanners, {
  type WorkbenchNotice,
} from '@/components/WorkbenchStatusBanners.vue'
import WorkbenchTopbar from '@/components/WorkbenchTopbar.vue'
import { useRightDrawer } from '@/composables/useRightDrawer'
import { useTaskQueue } from '@/composables/useTaskQueue'
import { useTheme } from '@/composables/useTheme'
import {
  extractOutputPath,
  MODULE_ORDER,
  MODULE_TITLES,
  useWorkbenchPrefs,
} from '@/composables/useWorkbenchPrefs'
import { runSilentUpdateCheck, useWorkbenchShortcuts } from '@/composables/useWorkbenchShortcuts'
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
const {
  rightDrawerOpen,
  leftSidebarOverlay,
  rightDrawerShellClass,
  rightDrawerShellStyle,
  toggleDrawer,
  clearDetail,
} = useRightDrawer()
const { runningTasks, runningModules, isModuleBusy, startTask, updateProgress, endTask } =
  useTaskQueue()

const { activeModule, sidebarOpen, recentFiles, recordRecentFile, clearRecentFiles } =
  useWorkbenchPrefs()
// 惰性挂载 + 保活已访问面板：切页不销毁组件，后台任务可继续运行且不丢结果
const visitedModules = ref<Set<WorkbenchModule>>(new Set([activeModule.value]))
const paletteOpen = ref(false)
const platformOpen = ref(false)
const pendingDeepLink = ref<DeepLinkPayload | null>(null)
const historyVersion = ref(0)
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
const droppedDirs = ref({ rename: '', sidecar: '', inspect: '' })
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
  clearDetail()
  // 切换页面时自动清理上一页面的提示/报错，避免跨页常驻干扰
  if (notice.value && notice.value.targetModule !== mod) {
    clearNoticeTimer()
    notice.value = null
  }
})
const activeTitle = computed(() => MODULE_TITLES[activeModule.value])

const clearNoticeTimer = () => {
  if (noticeTimer !== null) {
    window.clearTimeout(noticeTimer)
    noticeTimer = null
  }
}

const scheduleNoticeAutoDismiss = () => {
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
  if (targetModule) lastModuleNotice.set(targetModule, { kind, message, revealPath })
  notice.value = { kind, message, targetModule, revealPath }
  scheduleNoticeAutoDismiss()
}

const handleRevealPath = (path: string) =>
  void revealInFolder(path).catch((e) => handleNotify('error', String(e)))

async function applyFilePath(nextPath: string) {
  notice.value = null
  try {
    const res = await sniffFile(nextPath)
    if (activeModule.value === 'rename') {
      return handleNotify('info', '批量重命名仅支持拖入文件夹，请拖入目标目录。')
    }
    filePath.value = nextPath
    sniff.value = res
    recordRecentFile(nextPath)
    if (res.isChkFile) {
      activeModule.value = 'sidecar'
      if (res.pairedDataPath) {
        filePath.value = res.pairedDataPath
        handleNotify('info', `已自动关联同目录数据文件：${res.pairedDataPath}`)
      }
    }
  } catch (e) {
    const msg = String(e)
    if (msg.includes('所选路径是文件夹') || msg.includes('Is a directory')) {
      const dirName = nextPath.split(/[\\/]/).filter(Boolean).pop() || nextPath
      if (activeModule.value === 'rename') {
        droppedDirs.value.rename = nextPath
        return handleNotify('info', `已载入目录「${dirName}」`)
      }
      if (activeModule.value === 'sidecar') return void (droppedDirs.value.sidecar = nextPath)
      if (activeModule.value === 'inspect') return void (droppedDirs.value.inspect = nextPath)
      droppedDirs.value.rename = nextPath
      notice.value = {
        kind: 'info',
        message: `检测到文件夹「${dirName}」：当前模块仅支持单个文件，可用于批量重命名。`,
        targetModule: 'rename',
        actionLabel: '用于批量重命名 →',
      }
      return scheduleNoticeAutoDismiss()
    }
    handleNotify('error', msg)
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
  void syncActiveTasks(
    runningTasks.value.map((t) => ({
      taskId: t.id,
      module: t.module,
      label: t.label,
      filePath: filePath.value || null,
      startedAtMs: t.startedAt,
    })),
  )
}

function handleTaskStart(module: WorkbenchModule, taskId: string, label: string) {
  lastModuleNotice.delete(module)
  startTask(module, taskId, label)
  notice.value = null
  syncRecoverySnapshot()
}

const handleTaskProgress = (module: WorkbenchModule, progress: TaskProgress) =>
  updateProgress(module, progress)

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
    }).finally(() => {
      historyVersion.value += 1
    })
    if (activeModule.value !== module) {
      handleNotify('info', `「${MODULE_TITLES[module]}」${finished.label}已完成`, module)
    }
  }
}

const handleCancelTask = (taskId: string) => void cancelTask(taskId)
const handleJumpToLine = (lineNumber: number) => {
  jumpTargetLine.value = lineNumber
  activeModule.value = 'explore'
}
const handleOpenHistoryFile = (path: string, mod?: WorkbenchModule) => {
  void applyFilePath(path)
  if (mod && MODULE_ORDER.includes(mod)) activeModule.value = mod
}

function handleRecoverInterrupted() {
  const first = interruptedTasks.value[0]
  if (first?.filePath) void applyFilePath(first.filePath)
  if (first && MODULE_ORDER.includes(first.module as WorkbenchModule)) {
    activeModule.value = first.module as WorkbenchModule
  }
  interruptedTasks.value = []
}

useWorkbenchShortcuts({
  onEscape: () => {
    if (platformOpen.value) return void (platformOpen.value = false)
    if (settingsOpen.value) return void (settingsOpen.value = false)
    if (tipsOpen.value) return void (tipsOpen.value = false)
    if (notice.value) return void (clearNoticeTimer(), (notice.value = null))
  },
  onTogglePalette: () => (paletteOpen.value = !paletteOpen.value),
  onPickFile: () => void handlePickFile(),
  onToggleSettings: () => (settingsOpen.value = !settingsOpen.value),
  onToggleSidebar: () => (sidebarOpen.value = !sidebarOpen.value),
  onToggleRightDrawer: toggleDrawer,
  onToggleTheme: () => setThemeMode(isDark.value ? 'light' : 'dark'),
  onSelectModule: (mod) => (activeModule.value = mod),
})

onErrorCaptured((err) => {
  const msg = err instanceof Error ? err.message : String(err)
  fatalError.value = msg
  void logFrontendEvent('error', 'vue', msg)
  return false
})

onMounted(async () => {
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
    'check-update': () => runSilentUpdateCheck(handleNotify),
    'open-logs': () => void getDiagnosticSummary().then((d) => revealInFolder(d.logDir)),
    'command-palette': () => (paletteOpen.value = !paletteOpen.value),
    'toggle-sidebar': () => (sidebarOpen.value = !sidebarOpen.value),
    'toggle-theme': () => setThemeMode(isDark.value ? 'light' : 'dark'),
  })
})

onUnmounted(() => {
  clearNoticeTimer()
  unlistenDrop?.()
  unlistenMenu?.()
})
</script>

<template>
  <div
    class="relative flex h-screen select-none overflow-hidden bg-[var(--shell)] text-[var(--foreground)]"
  >
    <!-- 单一常驻侧栏折叠按钮：固定在红绿灯右侧 82px、中轴 24px，展开/收起永不卸载或位移，彻底消除闪烁 -->
    <button
      type="button"
      class="ot-tip absolute left-[82px] top-[10px] z-20 inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
      :data-tip="sidebarOpen ? '收起侧栏 ⌘\\' : '展开侧栏 ⌘\\'"
      :aria-label="sidebarOpen ? '收起侧栏' : '展开侧栏'"
      @click="sidebarOpen = !sidebarOpen"
    >
      <PanelLeft class="h-[15px] w-[15px]" :stroke-width="1.5" />
    </button>

    <PlatformLinkModal
      :open="platformOpen"
      :status="platformStatus"
      :current-file-path="filePath"
      :deep-link="pendingDeepLink"
      @close="platformOpen = false"
      @status-change="platformStatus = $event"
      @open-local-file="(path) => handleOpenHistoryFile(path, 'explore')"
      @task-start="(id, label) => handleTaskStart('sidecar', id, label)"
      @task-progress="(p) => handleTaskProgress('sidecar', p)"
      @task-end="handleTaskEnd('sidecar')"
      @notify="(k, m) => handleNotify(k, m, 'sidecar')"
    />

    <SettingsModal
      :open="settingsOpen"
      @close="settingsOpen = false"
      @open-tips="((settingsOpen = false), (tipsOpen = true))"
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

    <!-- 主体区：左侧全高侧栏（宽窗并排分栏、窄窗浮层滑出不挤压中间表单）+ 右侧四边圆角浮动画布 -->
    <div
      class="h-full overflow-hidden transition-[width,opacity] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none"
      :class="[
        leftSidebarOverlay
          ? 'absolute inset-y-0 left-0 z-15 bg-[var(--shell)] shadow-xl'
          : 'shrink-0',
        sidebarOpen ? 'w-52 opacity-100' : 'pointer-events-none w-0 opacity-0',
      ]"
      :aria-hidden="!sidebarOpen"
    >
      <WorkbenchSidebar
        :active-module="activeModule"
        :running-modules="runningModules"
        :recent-files="recentFiles"
        :platform-connected="platformStatus.connected"
        :platform-user-label="
          platformStatus.username ? `${platformStatus.username}@${platformStatus.tenantId}` : ''
        "
        @select="activeModule = $event"
        @open-palette="paletteOpen = true"
        @select-recent="applyFilePath"
        @clear-recent="clearRecentFiles"
        @open-platform="platformOpen = true"
        @open-settings="settingsOpen = true"
      />
    </div>

    <main
      class="relative my-1 mr-1 flex min-h-0 min-w-0 flex-1 select-text overflow-hidden rounded-xl border bg-[var(--canvas)] shadow-2xs transition-colors duration-150"
      :class="[
        sidebarOpen && !leftSidebarOverlay ? 'ml-0' : 'ml-1',
        isDragging ? 'border-dashed border-[var(--primary)]' : 'border-[var(--border)]/75',
      ]"
    >
      <div class="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        <WorkbenchTopbar
          :sidebar-open="sidebarOpen && !leftSidebarOverlay"
          :right-drawer-open="rightDrawerOpen"
          :has-running-tasks="runningTasks.length > 0"
          :active-title="activeTitle"
          :file-path="filePath"
          :sniff="sniff"
          :busy="false"
          :recent-files="recentFiles"
          :show-file-slot="activeModule !== 'rename'"
          @pick-file="handlePickFile"
          @select-recent="applyFilePath"
          @clear-recent="clearRecentFiles"
          @clear-file="clearFile"
          @open-palette="paletteOpen = true"
          @toggle-right-drawer="toggleDrawer"
          @reveal-file="handleRevealPath"
          @notify="handleNotify"
        />

        <div class="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto px-6 py-5">
          <div class="mx-auto flex min-h-0 w-full max-w-6xl flex-1 flex-col gap-4">
            <WorkbenchStatusBanners
              :interrupted-tasks="interruptedTasks"
              :fatal-error="fatalError"
              :running-tasks="runningTasks"
              :active-module="activeModule"
              :module-titles="MODULE_TITLES"
              :notice="notice"
              @recover-interrupted="handleRecoverInterrupted"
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
              <InspectPanel
                v-if="visitedModules.has('inspect')"
                v-show="activeModule === 'inspect'"
                :file-path="filePath"
                :sniff="sniff"
                :busy="isModuleBusy('inspect')"
                :dropped-dir="droppedDirs.inspect"
                @task-start="(id, label) => handleTaskStart('inspect', id, label)"
                @task-progress="(p) => handleTaskProgress('inspect', p)"
                @task-end="handleTaskEnd('inspect')"
                @jump-to-line="handleJumpToLine"
                @notify="(k, m) => handleNotify(k, m, 'inspect')"
              />
              <SidecarPanel
                v-if="visitedModules.has('sidecar')"
                v-show="activeModule === 'sidecar'"
                :file-path="filePath"
                :busy="isModuleBusy('sidecar')"
                :dropped-dir="droppedDirs.sidecar"
                @task-start="(id, label) => handleTaskStart('sidecar', id, label)"
                @task-progress="(p) => handleTaskProgress('sidecar', p)"
                @task-end="handleTaskEnd('sidecar')"
                @notify="(k, m) => handleNotify(k, m, 'sidecar')"
              />
              <ExplorePanel
                v-if="visitedModules.has('explore')"
                v-show="activeModule === 'explore'"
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
                v-show="activeModule === 'transform'"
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
                v-show="activeModule === 'reconcile'"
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
                v-show="activeModule === 'maskMock'"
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
                v-show="activeModule === 'recipe'"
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
                v-show="activeModule === 'logOps'"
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
                v-show="activeModule === 'rename'"
                :dropped-dir="droppedDirs.rename"
                @notify="(k, m) => handleNotify(k, m, 'rename')"
              />
            </div>
          </div>
        </div>
      </div>

      <!-- 全画布拖放毛玻璃引导浮层 -->
      <Transition name="overlay-fade">
        <div
          v-if="isDragging"
          class="pointer-events-none absolute inset-0 z-30 flex items-center justify-center bg-[var(--canvas)]/80 backdrop-blur-xs"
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

      <!-- 右侧可折叠「检视 / 活动」公共抽屉：单层 40px 顶栏同轴（对齐 ChatGPT / AGY），宽窗并排、窄窗浮层 -->
      <div
        class="h-full overflow-hidden motion-reduce:transition-none"
        :class="rightDrawerShellClass"
        :style="rightDrawerShellStyle"
        :aria-hidden="!rightDrawerOpen"
      >
        <WorkbenchRightDrawer
          :sidebar-open="sidebarOpen && !leftSidebarOverlay"
          :file-path="filePath"
          :sniff="sniff"
          :running-tasks="runningTasks"
          :module-titles="MODULE_TITLES"
          :history-version="historyVersion"
          @pick-file="handlePickFile"
          @open-file="handleOpenHistoryFile"
          @reveal-path="handleRevealPath"
          @jump-module="activeModule = $event"
          @cancel-task="handleCancelTask"
          @notify="handleNotify"
        />
      </div>
    </main>
  </div>
</template>
