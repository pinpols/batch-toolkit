<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import {
  Activity,
  Check,
  Copy,
  ExternalLink,
  FileSearch2,
  FolderOpen,
  Maximize2,
  Minimize2,
  PanelRight,
  ShieldCheck,
} from 'lucide-vue-next'

import RightDrawerActivityTab from '@/components/RightDrawerActivityTab.vue'
import { MIN_MAIN_PANE_WIDTH, useRightDrawer } from '@/composables/useRightDrawer'
import type { RunningTask } from '@/composables/useTaskQueue'
import { formatBytes } from '@/lib/format'
import type { FileSniffResult, WorkbenchModule } from '@/types/toolkit'

const props = defineProps<{
  sidebarOpen: boolean
  filePath: string
  sniff: FileSniffResult | null
  runningTasks: RunningTask[]
  moduleTitles: Record<WorkbenchModule, string>
  historyVersion: number
}>()

const emit = defineEmits<{
  pickFile: []
  openFile: [path: string, module?: WorkbenchModule]
  revealPath: [path: string]
  jumpModule: [module: WorkbenchModule]
  cancelTask: [taskId: string]
  notify: [kind: 'info' | 'error', message: string]
}>()

const {
  rightDrawerOpen,
  rightDrawerTab,
  rightDrawerWidth,
  rightDrawerExpanded,
  rightDrawerOverlay,
  mainPaneWidth,
  viewportWidth,
  isResizingRightDrawer,
  customDetail,
  closeDrawer,
  toggleDrawerExpanded,
  clearDetail,
  setDrawerWidth,
  clampDrawerWidth,
  resetDrawerWidth,
} = useRightDrawer()

const drawerRef = ref<HTMLElement | null>(null)
const copiedPath = ref(false)

let dragStartX = 0
let dragStartWidth = 0
let mainResizeObserver: ResizeObserver | null = null

function getMaxAllowedWidth(): number {
  const mainEl = drawerRef.value?.closest('main')
  if (!mainEl) return 960
  const width = Math.floor(mainEl.getBoundingClientRect().width)
  // 浮层模式下不挤压中间内容，允许拖到接近主画布全宽；分栏模式下严格保留 MIN_MAIN_PANE_WIDTH
  if (rightDrawerOverlay.value) {
    return Math.max(240, width - 48)
  }
  return width - MIN_MAIN_PANE_WIDTH
}

function syncMaxWidth() {
  viewportWidth.value = window.innerWidth
  const mainEl = drawerRef.value?.closest('main')
  if (mainEl) {
    mainPaneWidth.value = Math.floor(mainEl.getBoundingClientRect().width)
  }
  if (!rightDrawerOpen.value || rightDrawerExpanded.value) return
  clampDrawerWidth(getMaxAllowedWidth())
}

function onResizeMove(event: PointerEvent) {
  setDrawerWidth(dragStartWidth + (dragStartX - event.clientX), getMaxAllowedWidth())
}

function stopResize() {
  isResizingRightDrawer.value = false
  window.removeEventListener('pointermove', onResizeMove)
  window.removeEventListener('pointerup', stopResize)
  window.removeEventListener('pointercancel', stopResize)
  document.body.style.cursor = ''
}

function startResize(event: PointerEvent) {
  event.preventDefault()
  dragStartX = event.clientX
  const renderedWidth = drawerRef.value?.getBoundingClientRect().width
  dragStartWidth =
    renderedWidth && renderedWidth >= 200 ? Math.round(renderedWidth) : rightDrawerWidth.value
  rightDrawerExpanded.value = false
  isResizingRightDrawer.value = true
  document.body.style.cursor = 'col-resize'
  window.addEventListener('pointermove', onResizeMove)
  window.addEventListener('pointerup', stopResize)
  window.addEventListener('pointercancel', stopResize)
}

function handleResetWidth() {
  resetDrawerWidth(getMaxAllowedWidth())
}

onMounted(() => {
  syncMaxWidth()
  const mainEl = drawerRef.value?.closest('main')
  if (mainEl && typeof ResizeObserver !== 'undefined') {
    mainResizeObserver = new ResizeObserver(() => syncMaxWidth())
    mainResizeObserver.observe(mainEl)
  }
  window.addEventListener('resize', syncMaxWidth)
})

onUnmounted(() => {
  stopResize()
  mainResizeObserver?.disconnect()
  mainResizeObserver = null
  window.removeEventListener('resize', syncMaxWidth)
})

async function copyFilePath() {
  if (!props.filePath) return
  try {
    await navigator.clipboard.writeText(props.filePath)
    copiedPath.value = true
    window.setTimeout(() => (copiedPath.value = false), 1400)
  } catch {
    emit('notify', 'error', '复制路径失败')
  }
}

watch(
  () => rightDrawerOpen.value,
  (isOpen) => {
    if (isOpen) syncMaxWidth()
  },
  { immediate: true },
)
</script>

<template>
  <aside
    ref="drawerRef"
    class="relative flex h-full w-full min-w-[240px] select-text flex-col bg-[var(--canvas)]"
    :class="rightDrawerExpanded ? '' : 'border-l border-[var(--border)]/65'"
  >
    <!-- 左侧边缘隐形拖拽调宽手柄（全宽展开态隐藏；8px 舒适命中区，双击恢复默认 300px） -->
    <div
      v-if="!rightDrawerExpanded"
      class="absolute bottom-0 left-0 top-0 z-30 w-2 cursor-col-resize select-none"
      @pointerdown="startResize"
      @dblclick="handleResetWidth"
    />
    <!-- 单层 40px 顶栏（与左侧主顶栏严格等高同轴，无双层顶栏；右侧与收起态同位置放全宽与收起图标） -->
    <div
      data-tauri-drag-region
      class="flex h-10 shrink-0 items-center justify-between border-b border-[var(--border)]/50 pr-4"
      :class="rightDrawerExpanded && !sidebarOpen ? 'pl-[112px]' : 'pl-3'"
    >
      <div class="inline-flex items-center gap-0.5 rounded-lg bg-[var(--muted)]/75 p-0.5 text-xs">
        <button
          type="button"
          class="inline-flex h-6 cursor-pointer items-center gap-1 rounded-md px-2 text-[11px] transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :class="
            rightDrawerTab === 'inspect'
              ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-2xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
          "
          @click="rightDrawerTab = 'inspect'"
        >
          <FileSearch2 class="h-3 w-3" :stroke-width="1.6" />
          <span>检视</span>
        </button>
        <button
          type="button"
          class="inline-flex h-6 cursor-pointer items-center gap-1 rounded-md px-2 text-[11px] transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :class="
            rightDrawerTab === 'activity'
              ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-2xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
          "
          @click="rightDrawerTab = 'activity'"
        >
          <Activity class="h-3 w-3" :stroke-width="1.6" />
          <span>活动</span>
          <span
            v-if="runningTasks.length > 0"
            class="h-1.5 w-1.5 rounded-full bg-[var(--primary)] motion-safe:animate-pulse"
          />
        </button>
      </div>

      <div class="flex items-center gap-1">
        <button
          type="button"
          class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/75 hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :data-tip="rightDrawerExpanded ? '还原分栏' : '展开全宽'"
          data-tip-align="end"
          :aria-label="rightDrawerExpanded ? '还原分栏' : '展开全宽'"
          @click="toggleDrawerExpanded"
        >
          <Minimize2 v-if="rightDrawerExpanded" class="h-[15px] w-[15px]" :stroke-width="1.5" />
          <Maximize2 v-else class="h-[15px] w-[15px]" :stroke-width="1.5" />
        </button>
        <button
          type="button"
          class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-[var(--muted)]/80 text-[var(--foreground)] transition hover:bg-[var(--muted)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          data-tip="收起右侧栏 ⌘⇧\"
          data-tip-align="end"
          aria-label="收起右侧栏"
          @click="closeDrawer"
        >
          <PanelRight class="h-[15px] w-[15px]" :stroke-width="1.5" />
        </button>
      </div>
    </div>

    <!-- Tab 1: 文件信息与业务面板推送详情检视 -->
    <div v-if="rightDrawerTab === 'inspect'" class="flex-1 overflow-y-auto p-3 text-xs">
      <!-- 任意业务面板通过 useRightDrawer().inspectDetail(...) 推送的上下文详情 -->
      <div
        v-if="customDetail"
        class="mb-3 flex flex-col gap-2 rounded-lg border border-[var(--primary)]/30 bg-[var(--card)] p-2.5"
      >
        <div class="flex items-start justify-between gap-2">
          <div class="min-w-0">
            <div class="truncate text-xs font-semibold text-[var(--foreground)]">
              {{ customDetail.title }}
            </div>
            <div
              v-if="customDetail.subtitle"
              class="mt-0.5 truncate font-mono text-[11px] text-[var(--muted-foreground)]"
            >
              {{ customDetail.subtitle }}
            </div>
          </div>
          <button
            type="button"
            class="shrink-0 cursor-pointer rounded px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
            @click="clearDetail"
          >
            关闭
          </button>
        </div>
        <div
          v-if="customDetail.fields && customDetail.fields.length > 0"
          class="flex flex-col gap-1.5 border-t border-[var(--border)]/50 pt-2"
        >
          <div
            v-for="f in customDetail.fields"
            :key="f.label"
            class="flex items-baseline justify-between gap-2 text-[11px]"
          >
            <span class="shrink-0 text-[var(--muted-foreground)]">{{ f.label }}</span>
            <span
              class="min-w-0 truncate text-right text-[var(--foreground)]"
              :class="f.mono !== false ? 'font-mono tabular' : ''"
              :title="f.value"
            >
              {{ f.value }}
            </span>
          </div>
        </div>
        <pre
          v-if="customDetail.rawText"
          class="max-h-48 overflow-auto rounded-md bg-[var(--muted)]/60 p-2 font-mono text-[11px] leading-relaxed text-[var(--foreground)]"
          >{{ customDetail.rawText }}</pre>
      </div>

      <div
        v-if="!filePath && !customDetail"
        class="flex min-h-full flex-col items-center justify-center gap-2.5 px-6 pb-14 text-center"
      >
        <span
          class="inline-flex h-10 w-10 items-center justify-center rounded-xl bg-[var(--muted)]/75 text-[var(--muted-foreground)]"
        >
          <FolderOpen class="h-5 w-5" :stroke-width="1.5" />
        </span>
        <div class="text-[13px] font-medium text-[var(--foreground)]">未打开文件</div>
        <p class="max-w-[240px] text-[11px] leading-relaxed text-[var(--muted-foreground)]">
          打开或拖入文件后，在此查看体积、换行、分隔符与配套 .chk 状态
        </p>
        <button
          type="button"
          class="mt-1 inline-flex h-7 cursor-pointer items-center gap-1 rounded-lg border border-[var(--primary)]/30 bg-[var(--primary)]/10 px-3 text-[11px] font-medium text-[var(--primary)] transition hover:bg-[var(--primary)]/16"
          @click="emit('pickFile')"
        >
          打开文件
        </button>
      </div>

      <div v-else class="flex flex-col gap-3">
        <!-- 文件标题与快捷操作 -->
        <div class="rounded-lg border border-[var(--border)]/80 bg-[var(--card)] p-2.5">
          <div class="min-w-0">
            <div class="truncate font-mono text-xs font-medium text-[var(--foreground)]">
              {{ sniff?.fileName || filePath.split(/[\\/]/).pop() }}
            </div>
            <div class="mt-0.5 break-all font-mono text-[11px] text-[var(--muted-foreground)]">
              {{ filePath }}
            </div>
          </div>
          <div class="mt-2 flex items-center gap-1.5 border-t border-[var(--border)]/50 pt-2">
            <button
              type="button"
              class="inline-flex h-6 cursor-pointer items-center gap-1 rounded px-1.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              @click="emit('revealPath', filePath)"
            >
              <ExternalLink class="h-3 w-3" /> 访达
            </button>
            <button
              type="button"
              class="inline-flex h-6 cursor-pointer items-center gap-1 rounded px-1.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              @click="copyFilePath"
            >
              <Check v-if="copiedPath" class="h-3 w-3 text-[var(--success)]" />
              <Copy v-else class="h-3 w-3" />
              {{ copiedPath ? '已复制' : '复制路径' }}
            </button>
            <button
              type="button"
              class="ml-auto inline-flex h-6 cursor-pointer items-center gap-1 rounded px-1.5 text-[11px] text-[var(--primary)] transition hover:bg-[var(--primary)]/10"
              @click="emit('pickFile')"
            >
              切换
            </button>
          </div>
        </div>

        <!-- 嗅探元数据栅格 -->
        <div v-if="sniff" class="grid grid-cols-2 gap-2">
          <div class="rounded-lg border border-[var(--border)]/70 bg-[var(--card)] p-2.5">
            <div class="text-[11px] text-[var(--muted-foreground)]">文件体积</div>
            <div class="mt-0.5 font-mono text-xs font-semibold tabular text-[var(--foreground)]">
              {{ formatBytes(sniff.byteSize) }}
            </div>
          </div>
          <div class="rounded-lg border border-[var(--border)]/70 bg-[var(--card)] p-2.5">
            <div class="text-[11px] text-[var(--muted-foreground)]">换行风格</div>
            <div class="mt-0.5 font-mono text-xs font-semibold text-[var(--foreground)]">
              {{ sniff.lineEnding }}
            </div>
          </div>
          <div class="rounded-lg border border-[var(--border)]/70 bg-[var(--card)] p-2.5">
            <div class="text-[11px] text-[var(--muted-foreground)]">格式探测</div>
            <div class="mt-0.5 font-mono text-xs font-semibold tabular text-[var(--foreground)]">
              <template v-if="sniff.suggestedDelimiter">
                "{{ sniff.suggestedDelimiter === '\t' ? '\\t' : sniff.suggestedDelimiter }}" ·
                {{ sniff.estimatedColumns }} 列
              </template>
              <template v-else-if="sniff.suggestedFixedByteWidth">
                定长 {{ sniff.suggestedFixedByteWidth }} B
              </template>
              <template v-else>纯文本</template>
            </div>
          </div>
          <div class="rounded-lg border border-[var(--border)]/70 bg-[var(--card)] p-2.5">
            <div class="text-[11px] text-[var(--muted-foreground)]">UTF-8 BOM</div>
            <div class="mt-0.5 font-mono text-xs font-semibold text-[var(--foreground)]">
              {{ sniff.hasUtf8Bom ? '含 BOM' : '无' }}
            </div>
          </div>
        </div>

        <!-- 配套 .chk 状态 -->
        <div
          v-if="sniff"
          class="flex items-center justify-between gap-2 rounded-lg border border-[var(--border)]/70 bg-[var(--card)] px-2.5 py-2"
        >
          <div class="flex min-w-0 items-center gap-1.5">
            <ShieldCheck
              class="h-3.5 w-3.5 shrink-0"
              :class="
                sniff.pairedChkPath ? 'text-[var(--success)]' : 'text-[var(--muted-foreground)]'
              "
            />
            <span class="truncate text-[11px] text-[var(--foreground)]">
              {{ sniff.pairedChkPath ? '已检测到配套 .chk' : '暂无配套 .chk' }}
            </span>
          </div>
          <button
            type="button"
            class="shrink-0 cursor-pointer rounded px-1.5 py-0.5 text-[11px] font-medium text-[var(--primary)] transition hover:bg-[var(--primary)]/10"
            @click="emit('jumpModule', 'sidecar')"
          >
            {{ sniff.pairedChkPath ? '去核验' : '去生成' }}
          </button>
        </div>
      </div>
    </div>

    <!-- Tab 2: 任务活动（运行队列 + 高密度圆角历史流） -->
    <RightDrawerActivityTab
      v-else
      :active="rightDrawerOpen && rightDrawerTab === 'activity'"
      :running-tasks="runningTasks"
      :module-titles="moduleTitles"
      :history-version="historyVersion"
      @open-file="(path, mod) => emit('openFile', path, mod)"
      @reveal-path="emit('revealPath', $event)"
      @jump-module="emit('jumpModule', $event)"
      @cancel-task="emit('cancelTask', $event)"
      @notify="(k, m) => emit('notify', k, m)"
    />
  </aside>
</template>
