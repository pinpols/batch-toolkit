<script setup lang="ts">
import { computed, onErrorCaptured, onMounted, onUnmounted, ref, watch } from 'vue'
import { Upload } from 'lucide-vue-next'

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
import WindowNavControls from '@/components/WindowNavControls.vue'
import WorkbenchRightDrawer from '@/components/WorkbenchRightDrawer.vue'
import WorkbenchSidebar from '@/components/WorkbenchSidebar.vue'
import WorkbenchStatusBanners from '@/components/WorkbenchStatusBanners.vue'
import WorkbenchTopbar from '@/components/WorkbenchTopbar.vue'
import { formatPlatformUserLabel } from '@/composables/usePlatformCredentials'
import { useRightDrawer } from '@/composables/useRightDrawer'
import {
  buildTaskHistoryRecord,
  toInterruptedTaskSnapshots,
  useTaskQueue,
} from '@/composables/useTaskQueue'
import { useTheme } from '@/composables/useTheme'
import { useWorkbenchNotice } from '@/composables/useWorkbenchNotice'
import {
  MODULE_GROUPS,
  MODULE_ORDER,
  MODULE_TITLES,
  TASK_SLOT_TITLES,
  useWorkbenchPrefs,
} from '@/composables/useWorkbenchPrefs'
import {
  runSilentUpdateCheck,
  useAsyncUnlisteners,
  useWorkbenchShortcuts,
} from '@/composables/useWorkbenchShortcuts'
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
import {
  getDiagnosticSummary,
  listenDeepLink,
  listenMenuAction,
  logFrontendEvent,
} from '@/lib/ipcOps'
import type {
  DeepLinkPayload,
  FileSniffResult,
  InterruptedTask,
  PlatformSessionStatus,
  TaskOutcome,
  TaskProgress,
  TaskSlot,
  WorkbenchModule,
} from '@/types/toolkit'

const { isDark, setThemeMode } = useTheme()
const { rightDrawerOpen, rightDrawerShellClass, rightDrawerShellStyle, toggleDrawer, clearDetail } =
  useRightDrawer()
const { runningTasks, runningModules, isModuleBusy, startTask, updateProgress, endTask } =
  useTaskQueue()

const {
  activeModule,
  sidebarOpen,
  recentFiles,
  canGoBack,
  canGoForward,
  goBack,
  goForward,
  recordRecentFile,
} = useWorkbenchPrefs()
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
const fileVersion = ref(0)
const droppedDirs = ref({ rename: '', sidecar: '', inspect: '' })
const sniff = ref<FileSniffResult | null>(null)
const isDragging = ref(false)
const jumpTargetLine = ref<number | null>(null)
const jumpTargetSeq = ref(0)
const fatalError = ref<string | null>(null)
const interruptedTasks = ref<InterruptedTask[]>([])
const { notice, clearNoticeTimer, scheduleNoticeAutoDismiss, dismissNotice, handleNotify } =
  useWorkbenchNotice()
let fileApplySeq = 0
const { register: registerListener, isDisposed } = useAsyncUnlisteners()
const detectedDelimiter = computed(() => sniff.value?.suggestedDelimiter ?? ',')

watch(activeModule, (mod) => {
  if (!visitedModules.value.has(mod)) visitedModules.value = new Set([...visitedModules.value, mod])
  clearDetail()
  if (notice.value && notice.value.targetModule !== mod) dismissNotice()
})
const activeTitle = computed(() => MODULE_TITLES[activeModule.value])

const handleRevealPath = (path: string) =>
  void revealInFolder(path).catch((e) => handleNotify('error', String(e)))

function setCurrentFile(path: string) {
  filePath.value = path
  fileVersion.value += 1
}

async function applyFilePath(nextPath: string) {
  const seq = ++fileApplySeq
  notice.value = null
  try {
    const res = await sniffFile(nextPath)
    if (seq !== fileApplySeq) return
    if (activeModule.value === 'rename') {
      return handleNotify('info', '批量重命名仅支持拖入文件夹，请拖入目标目录。')
    }
    jumpTargetLine.value = null
    if (res.isChkFile && res.pairedDataPath) {
      const pairedPath = res.pairedDataPath
      let pairedSniff: FileSniffResult | null = null
      let pairedError: unknown = null
      try {
        pairedSniff = await sniffFile(pairedPath)
      } catch (err) {
        pairedError = err
      }
      if (seq !== fileApplySeq) return
      activeModule.value = 'sidecar'
      setCurrentFile(pairedPath)
      sniff.value = pairedSniff
      recordRecentFile(pairedPath)
      if (pairedError !== null) {
        handleNotify(
          'error',
          `已关联同目录数据文件 ${pairedPath}，但读取文件元数据失败：${String(pairedError)}`,
        )
      } else {
        handleNotify('info', `已自动关联同目录数据文件：${pairedPath}`)
      }
      return
    }
    setCurrentFile(nextPath)
    sniff.value = res
    recordRecentFile(nextPath)
    if (res.isChkFile) activeModule.value = 'sidecar'
  } catch (e) {
    if (seq !== fileApplySeq) return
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
  fileApplySeq += 1
  setCurrentFile('')
  sniff.value = null
  notice.value = null
  jumpTargetLine.value = null
}

function syncRecoverySnapshot() {
  void syncActiveTasks(toInterruptedTaskSnapshots(runningTasks.value))
}

function handleTaskStart(slot: TaskSlot, taskId: string, label: string, inputPath?: string | null) {
  const snapshotPath = inputPath !== undefined ? inputPath : filePath.value || null
  if (!startTask(slot, taskId, label, snapshotPath)) return
  notice.value = null
  syncRecoverySnapshot()
}

const handleTaskProgress = (slot: TaskSlot, taskId: string, progress: TaskProgress) =>
  updateProgress(slot, taskId, progress)

function handleTaskEnd(slot: TaskSlot, taskId: string, outcome?: TaskOutcome) {
  const finished = endTask(slot, taskId)
  if (!finished) return
  syncRecoverySnapshot()
  const record = buildTaskHistoryRecord(finished, outcome)
  void appendTaskHistory(record).finally(() => (historyVersion.value += 1))
  if (record.status === 'success' && slot !== 'platform' && activeModule.value !== slot) {
    handleNotify('info', `「${TASK_SLOT_TITLES[slot]}」${finished.label}已完成`, slot)
  }
}

const handleCancelTask = (taskId: string) => void cancelTask(taskId)
const handleJumpToLine = (lineNumber: number) => {
  jumpTargetLine.value = lineNumber
  jumpTargetSeq.value += 1
  activeModule.value = 'explore'
}
const handleJumpTaskSlot = (slot: TaskSlot) => {
  if (slot === 'platform') platformOpen.value = true
  else activeModule.value = slot
}
const handleOpenHistoryFile = (path: string, mod?: TaskSlot) => {
  if (mod === 'platform') platformOpen.value = true
  else if (mod && MODULE_ORDER.includes(mod)) activeModule.value = mod
  void applyFilePath(path)
}

function handleRecoverInterrupted() {
  const first = interruptedTasks.value[0]
  if (first?.module === 'platform') platformOpen.value = true
  else if (first && MODULE_ORDER.includes(first.module as WorkbenchModule)) {
    activeModule.value = first.module as WorkbenchModule
  }
  if (first?.filePath) void applyFilePath(first.filePath)
  interruptedTasks.value = []
}

useWorkbenchShortcuts({
  onEscape: () => {
    if (paletteOpen.value) return void (paletteOpen.value = false)
    if (tipsOpen.value) return void (tipsOpen.value = false)
    if (settingsOpen.value) return void (settingsOpen.value = false)
    if (platformOpen.value) return void (platformOpen.value = false)
    if (notice.value) return void dismissNotice()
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
  if (isDisposed()) return
  platformStatus.value = pStatus
  if (deepLink) {
    pendingDeepLink.value = deepLink
    platformOpen.value = true
  }
  if (initialFile) void applyFilePath(initialFile)
  if (recovered.length > 0) interruptedTasks.value = recovered
  registerListener(
    listenFileDrop(
      (paths) => paths[0] && void applyFilePath(paths[0]),
      (hovering) => (isDragging.value = hovering),
    ),
  )
  registerListener(
    listenMenuAction({
      'open-file': () => void handlePickFile(),
      'open-tips': () => (tipsOpen.value = true),
      'open-settings': () => (settingsOpen.value = true),
      'check-update': () => runSilentUpdateCheck(handleNotify),
      'open-logs': () => void getDiagnosticSummary().then((d) => revealInFolder(d.logDir)),
      'command-palette': () => (paletteOpen.value = !paletteOpen.value),
      'toggle-sidebar': () => (sidebarOpen.value = !sidebarOpen.value),
      'toggle-theme': () => setThemeMode(isDark.value ? 'light' : 'dark'),
    }),
  )
  registerListener(
    listenDeepLink((payload) => {
      pendingDeepLink.value = payload
      platformOpen.value = true
    }),
  )
})

onUnmounted(() => {
  clearNoticeTimer()
})
</script>

<template>
  <div
    class="relative flex h-screen select-none overflow-hidden bg-[var(--shell)] text-[var(--foreground)]"
  >
    <WindowNavControls
      :sidebar-open="sidebarOpen"
      :can-go-back="canGoBack"
      :can-go-forward="canGoForward"
      @toggle-sidebar="sidebarOpen = !sidebarOpen"
      @go-back="goBack"
      @go-forward="goForward"
      @open-palette="paletteOpen = true"
    />

    <PlatformLinkModal
      :open="platformOpen"
      :status="platformStatus"
      :current-file-path="filePath"
      :deep-link="pendingDeepLink"
      :uploading="isModuleBusy('platform')"
      @close="platformOpen = false"
      @status-change="platformStatus = $event"
      @open-local-file="(path) => handleOpenHistoryFile(path, 'explore')"
      @task-start="(id, label, p) => handleTaskStart('platform', id, label, p)"
      @task-progress="(id, p) => handleTaskProgress('platform', id, p)"
      @task-end="(id, o) => handleTaskEnd('platform', id, o)"
      @notify="(k, m) => handleNotify(k, m, 'platform')"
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

    <!-- 主体区：左侧全高侧栏（始终并排分栏，250ms 平滑收起展开）+ 右侧四边圆角浮动画布 -->
    <div
      class="h-full shrink-0 overflow-hidden transition-[width,opacity] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none"
      :class="sidebarOpen ? 'w-52 opacity-100' : 'pointer-events-none w-0 opacity-0'"
      :aria-hidden="!sidebarOpen"
    >
      <WorkbenchSidebar
        :active-module="activeModule"
        :running-modules="runningModules"
        :platform-connected="platformStatus.connected"
        :platform-user-label="formatPlatformUserLabel(platformStatus)"
        @select="activeModule = $event"
        @open-platform="platformOpen = true"
        @open-settings="settingsOpen = true"
      />
    </div>

    <main
      class="relative my-1 mr-1 flex min-h-0 min-w-0 flex-1 select-text overflow-hidden rounded-xl border bg-[var(--canvas)] shadow-2xs transition-colors duration-150"
      :class="[
        sidebarOpen ? 'ml-0' : 'ml-1',
        isDragging ? 'border-dashed border-[var(--primary)]' : 'border-[var(--border)]/75',
      ]"
    >
      <div class="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        <WorkbenchTopbar
          :sidebar-open="sidebarOpen"
          :right-drawer-open="rightDrawerOpen"
          :has-running-tasks="runningTasks.length > 0"
          :active-group="MODULE_GROUPS[activeModule]"
          :active-title="activeTitle"
          :file-path="filePath"
          :sniff="sniff"
          :busy="false"
          :show-file-slot="activeModule !== 'rename'"
          @pick-file="handlePickFile"
          @clear-file="clearFile"
          @toggle-right-drawer="toggleDrawer"
          @reveal-file="handleRevealPath"
          @notify="handleNotify"
        />

        <div class="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto px-5 py-4">
          <div class="@container mx-auto flex min-h-0 w-full max-w-6xl flex-1 flex-col gap-4">
            <WorkbenchStatusBanners
              :interrupted-tasks="interruptedTasks"
              :fatal-error="fatalError"
              :running-tasks="runningTasks"
              :active-module="activeModule"
              :module-titles="TASK_SLOT_TITLES"
              :notice="notice"
              @recover-interrupted="handleRecoverInterrupted"
              @dismiss-interrupted="interruptedTasks = []"
              @dismiss-fatal="fatalError = null"
              @jump-module="handleJumpTaskSlot"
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
                :file-version="fileVersion"
                :sniff="sniff"
                :busy="isModuleBusy('inspect')"
                :dropped-dir="droppedDirs.inspect"
                @task-start="(id, label, p) => handleTaskStart('inspect', id, label, p)"
                @task-progress="(id, p) => handleTaskProgress('inspect', id, p)"
                @task-end="(id, o) => handleTaskEnd('inspect', id, o)"
                @jump-to-line="handleJumpToLine"
                @notify="(k, m) => handleNotify(k, m, 'inspect')"
              />
              <SidecarPanel
                v-if="visitedModules.has('sidecar')"
                v-show="activeModule === 'sidecar'"
                :file-path="filePath"
                :file-version="fileVersion"
                :busy="isModuleBusy('sidecar')"
                :dropped-dir="droppedDirs.sidecar"
                @task-start="(id, label, p) => handleTaskStart('sidecar', id, label, p)"
                @task-progress="(id, p) => handleTaskProgress('sidecar', id, p)"
                @task-end="(id, o) => handleTaskEnd('sidecar', id, o)"
                @notify="(k, m) => handleNotify(k, m, 'sidecar')"
              />
              <ExplorePanel
                v-if="visitedModules.has('explore')"
                v-show="activeModule === 'explore'"
                :file-path="filePath"
                :file-version="fileVersion"
                :delimiter="detectedDelimiter"
                :highlight-line="jumpTargetLine"
                :highlight-seq="jumpTargetSeq"
                :busy="isModuleBusy('explore')"
                @task-start="(id, label, p) => handleTaskStart('explore', id, label, p)"
                @task-progress="(id, p) => handleTaskProgress('explore', id, p)"
                @task-end="(id, o) => handleTaskEnd('explore', id, o)"
                @notify="(k, m) => handleNotify(k, m, 'explore')"
              />
              <TransformPanel
                v-if="visitedModules.has('transform')"
                v-show="activeModule === 'transform'"
                :file-path="filePath"
                :file-version="fileVersion"
                :delimiter="detectedDelimiter"
                :busy="isModuleBusy('transform')"
                @task-start="(id, label, p) => handleTaskStart('transform', id, label, p)"
                @task-progress="(id, p) => handleTaskProgress('transform', id, p)"
                @task-end="(id, o) => handleTaskEnd('transform', id, o)"
                @notify="(k, m) => handleNotify(k, m, 'transform')"
              />
              <ReconcilePanel
                v-if="visitedModules.has('reconcile')"
                v-show="activeModule === 'reconcile'"
                :file-path="filePath"
                :file-version="fileVersion"
                :delimiter="detectedDelimiter"
                :busy="isModuleBusy('reconcile')"
                @task-start="(id, label, p) => handleTaskStart('reconcile', id, label, p)"
                @task-progress="(id, p) => handleTaskProgress('reconcile', id, p)"
                @task-end="(id, o) => handleTaskEnd('reconcile', id, o)"
                @notify="(k, m) => handleNotify(k, m, 'reconcile')"
              />
              <MaskMockPanel
                v-if="visitedModules.has('maskMock')"
                v-show="activeModule === 'maskMock'"
                :file-path="filePath"
                :file-version="fileVersion"
                :delimiter="detectedDelimiter"
                :busy="isModuleBusy('maskMock')"
                @task-start="(id, label, p) => handleTaskStart('maskMock', id, label, p)"
                @task-progress="(id, p) => handleTaskProgress('maskMock', id, p)"
                @task-end="(id, o) => handleTaskEnd('maskMock', id, o)"
                @notify="(k, m) => handleNotify(k, m, 'maskMock')"
              />
              <RecipePanel
                v-if="visitedModules.has('recipe')"
                v-show="activeModule === 'recipe'"
                :file-path="filePath"
                :file-version="fileVersion"
                :delimiter="detectedDelimiter"
                :busy="isModuleBusy('recipe')"
                @task-start="(id, label, p) => handleTaskStart('recipe', id, label, p)"
                @task-progress="(id, p) => handleTaskProgress('recipe', id, p)"
                @task-end="(id, o) => handleTaskEnd('recipe', id, o)"
                @notify="(k, m) => handleNotify(k, m, 'recipe')"
              />
              <LogAnalyzerPanel
                v-if="visitedModules.has('logOps')"
                v-show="activeModule === 'logOps'"
                :file-path="filePath"
                :file-version="fileVersion"
                :busy="isModuleBusy('logOps')"
                @task-start="(id, label, p) => handleTaskStart('logOps', id, label, p)"
                @task-progress="(id, p) => handleTaskProgress('logOps', id, p)"
                @task-end="(id, o) => handleTaskEnd('logOps', id, o)"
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

      <!-- 右侧可折叠「检视 / 活动」公共抽屉：始终并排分栏、单层 40px 顶栏同轴 -->
      <div
        class="h-full overflow-hidden motion-reduce:transition-none"
        :class="rightDrawerShellClass"
        :style="rightDrawerShellStyle"
        :aria-hidden="!rightDrawerOpen"
      >
        <WorkbenchRightDrawer
          :sidebar-open="sidebarOpen"
          :running-tasks="runningTasks"
          :module-titles="TASK_SLOT_TITLES"
          :history-version="historyVersion"
          @open-file="handleOpenHistoryFile"
          @reveal-path="handleRevealPath"
          @jump-module="handleJumpTaskSlot"
          @cancel-task="handleCancelTask"
          @notify="handleNotify"
        />
      </div>
    </main>
  </div>
</template>
