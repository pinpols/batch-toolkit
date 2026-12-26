<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import { Activity, Maximize2, Minimize2, PanelRight } from 'lucide-vue-next'

import RightDrawerActivityTab from '@/components/RightDrawerActivityTab.vue'
import { MIN_MAIN_PANE_WIDTH, useRightDrawer } from '@/composables/useRightDrawer'
import type { RunningTask } from '@/composables/useTaskQueue'
import type { WorkbenchModule } from '@/types/toolkit'

defineProps<{
  sidebarOpen: boolean
  runningTasks: RunningTask[]
  moduleTitles: Record<WorkbenchModule, string>
  historyVersion: number
}>()

const emit = defineEmits<{
  openFile: [path: string, module?: WorkbenchModule]
  revealPath: [path: string]
  jumpModule: [module: WorkbenchModule]
  cancelTask: [taskId: string]
  notify: [kind: 'info' | 'error', message: string]
}>()

const {
  rightDrawerOpen,
  rightDrawerWidth,
  rightDrawerExpanded,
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

let dragStartX = 0
let dragStartWidth = 0
let mainResizeObserver: ResizeObserver | null = null

function getMaxAllowedWidth(): number {
  const mainEl = drawerRef.value?.closest('main')
  if (!mainEl) return 960
  return Math.floor(mainEl.getBoundingClientRect().width - MIN_MAIN_PANE_WIDTH)
}

function syncMaxWidth() {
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

    <!-- 单层 40px 顶栏（与左侧主顶栏严格等高同轴） -->
    <div
      data-tauri-drag-region
      class="flex h-10 shrink-0 items-center justify-between border-b border-[var(--border)]/50 pr-4"
      :class="rightDrawerExpanded && !sidebarOpen ? 'pl-[204px]' : 'pl-3.5'"
    >
      <div class="inline-flex items-center gap-1.5 text-sm font-medium text-[var(--foreground)]">
        <Activity class="h-3.5 w-3.5 text-[var(--muted-foreground)]" :stroke-width="1.6" />
        <span>活动</span>
        <span
          v-if="runningTasks.length > 0"
          class="h-1.5 w-1.5 rounded-full bg-[var(--primary)] motion-safe:animate-pulse"
        />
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

    <!-- 任意业务面板通过 useRightDrawer().inspectDetail(...) 推送的上下文详情卡片 -->
    <div
      v-if="customDetail"
      class="shrink-0 border-b border-[var(--border)]/50 bg-[var(--card)]/70 p-3 text-xs"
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
        class="mt-2 flex flex-col gap-1.5 border-t border-[var(--border)]/45 pt-2"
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
        class="mt-2 max-h-48 overflow-auto rounded-md bg-[var(--muted)]/60 p-2 font-mono text-[11px] leading-relaxed text-[var(--foreground)]"
        >{{ customDetail.rawText }}</pre>
    </div>

    <!-- 任务活动（运行队列 + 高密度圆角历史流） -->
    <RightDrawerActivityTab
      :active="rightDrawerOpen"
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
