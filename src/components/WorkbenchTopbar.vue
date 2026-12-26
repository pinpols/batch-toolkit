<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import {
  Check,
  Copy,
  ExternalLink,
  FolderOpen,
  History,
  PanelRight,
  Search,
  X,
} from 'lucide-vue-next'

import { formatBytes } from '@/lib/format'
import type { FileSniffResult } from '@/types/toolkit'

const props = defineProps<{
  sidebarOpen: boolean
  rightDrawerOpen: boolean
  hasRunningTasks?: boolean
  activeTitle: string
  filePath: string
  sniff: FileSniffResult | null
  busy: boolean
  recentFiles: string[]
  showFileSlot?: boolean
}>()

const emit = defineEmits<{
  pickFile: []
  selectRecent: [path: string]
  clearRecent: []
  clearFile: []
  openPalette: []
  toggleRightDrawer: []
  revealFile: [path: string]
  notify: [kind: 'info' | 'error', message: string]
}>()

const recentMenuOpen = ref(false)
const recentMenuRef = ref<HTMLElement | null>(null)
const copiedPath = ref(false)

function parentDirLabel(fullPath: string): string {
  const parts = fullPath.split(/[\\/]/)
  if (parts.length <= 2) return ''
  return parts.slice(-3, -1).join('/')
}

async function copyCurrentPath() {
  if (!props.filePath) return
  try {
    await navigator.clipboard.writeText(props.filePath)
    copiedPath.value = true
    window.setTimeout(() => {
      copiedPath.value = false
    }, 1400)
  } catch {
    emit('notify', 'error', '复制文件路径失败')
  }
}

function handlePickRecent(path: string) {
  recentMenuOpen.value = false
  emit('selectRecent', path)
}

function handleClearRecent() {
  recentMenuOpen.value = false
  emit('clearRecent')
}

function handleDocumentPointerDown(event: MouseEvent) {
  if (!recentMenuOpen.value) return
  if (recentMenuRef.value && !recentMenuRef.value.contains(event.target as Node)) {
    recentMenuOpen.value = false
  }
}

function handleEscape(event: KeyboardEvent) {
  if (event.key === 'Escape' && recentMenuOpen.value) {
    recentMenuOpen.value = false
  }
}

onMounted(() => {
  document.addEventListener('mousedown', handleDocumentPointerDown)
  window.addEventListener('keydown', handleEscape)
})

onUnmounted(() => {
  document.removeEventListener('mousedown', handleDocumentPointerDown)
  window.removeEventListener('keydown', handleEscape)
})
</script>

<template>
  <!-- 右侧圆角画布内嵌单层 40px 顶栏（与右侧抽屉 40px 顶栏严格同轴，无双层顶栏） -->
  <header
    data-tauri-drag-region
    class="flex h-10 shrink-0 items-center justify-between gap-4 bg-[var(--canvas)] pr-4 transition-[padding-left] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none"
    :class="sidebarOpen ? 'pl-5' : 'pl-[112px]'"
  >
    <div data-tauri-drag-region class="flex min-w-0 items-center gap-1.5">
      <div
        class="flex shrink-0 items-center gap-0.5 overflow-hidden transition-[max-width,opacity] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none"
        :class="sidebarOpen ? 'pointer-events-none max-w-0 opacity-0' : 'max-w-20 pr-1 opacity-100'"
      >
        <button
          type="button"
          class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          data-tip="命令面板 ⌘K"
          aria-label="命令面板"
          @click="emit('openPalette')"
        >
          <Search class="h-[15px] w-[15px]" :stroke-width="1.5" />
        </button>

        <div v-if="recentFiles.length > 0" ref="recentMenuRef" class="relative">
          <button
            type="button"
            :disabled="busy"
            class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 disabled:pointer-events-none disabled:opacity-45 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            data-tip="最近文件"
            aria-label="最近打开的文件"
            @click="recentMenuOpen = !recentMenuOpen"
          >
            <History class="h-[15px] w-[15px]" :stroke-width="1.5" />
          </button>
          <div
            v-if="recentMenuOpen"
            class="absolute left-0 top-9 z-30 w-80 rounded-xl border border-[var(--border)] bg-[var(--card)] p-1.5 shadow-lg"
          >
            <div class="flex items-center justify-between px-2 py-1">
              <span class="text-[11px] font-medium text-[var(--muted-foreground)]">
                最近打开的文件
              </span>
              <button
                type="button"
                class="cursor-pointer rounded px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
                @click="handleClearRecent"
              >
                清空
              </button>
            </div>
            <button
              v-for="item in recentFiles"
              :key="item"
              type="button"
              class="flex w-full cursor-pointer flex-col rounded-lg px-2 py-1.5 text-left transition hover:bg-[var(--muted)]"
              :title="item"
              @click="handlePickRecent(item)"
            >
              <span class="truncate font-mono text-[11px] font-medium text-[var(--foreground)]">
                {{ item.split(/[\\/]/).pop() || item }}
              </span>
              <span
                v-if="parentDirLabel(item)"
                class="truncate font-mono text-[11px] text-[var(--muted-foreground)]"
              >
                {{ parentDirLabel(item) }}
              </span>
            </button>
          </div>
        </div>
      </div>

      <h1
        data-tauri-drag-region
        class="truncate text-[13px] font-medium tracking-tight text-[var(--foreground)]"
      >
        {{ activeTitle }}
      </h1>
    </div>

    <div class="flex min-w-0 items-center gap-2">
      <!-- 全局统一文件上下文槽：纯目录模块（如批量重命名）自动隐藏 -->
      <template v-if="showFileSlot !== false">
        <div
          v-if="filePath"
          class="flex h-7 max-w-md items-center gap-1.5 rounded-lg bg-[var(--muted)]/60 px-2.5 text-[11px] transition hover:bg-[var(--muted)]/85"
        >
          <button
            type="button"
            :disabled="busy"
            class="flex min-w-0 cursor-pointer items-center gap-1.5 rounded text-left transition hover:text-[var(--primary)] disabled:pointer-events-none disabled:opacity-60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            :title="`点击切换文件 (⌘O)\n${filePath}`"
            @click="emit('pickFile')"
          >
            <FolderOpen
              class="h-3.5 w-3.5 shrink-0 text-[var(--muted-foreground)]"
              :stroke-width="1.5"
            />
            <span class="truncate font-mono text-[var(--foreground)]">
              {{ sniff?.fileName || filePath }}
            </span>
          </button>
          <span v-if="sniff" class="shrink-0 font-mono tabular text-[var(--muted-foreground)]">
            {{ formatBytes(sniff.byteSize) }}
          </span>
          <button
            type="button"
            class="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--card)] hover:text-[var(--foreground)]"
            title="在访达 / 资源管理器中显示"
            @click="emit('revealFile', filePath)"
          >
            <ExternalLink class="h-3 w-3" :stroke-width="1.6" />
          </button>
          <button
            type="button"
            class="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--card)] hover:text-[var(--foreground)]"
            :title="copiedPath ? '已复制路径' : '复制绝对路径'"
            @click="copyCurrentPath"
          >
            <Check v-if="copiedPath" class="h-3 w-3 text-[var(--success)]" :stroke-width="1.8" />
            <Copy v-else class="h-3 w-3" :stroke-width="1.6" />
          </button>
          <button
            v-if="!busy"
            type="button"
            class="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--card)] hover:text-[var(--foreground)]"
            title="关闭当前文件"
            @click="emit('clearFile')"
          >
            <X class="h-3 w-3" :stroke-width="1.6" />
          </button>
        </div>

        <button
          v-else
          type="button"
          :disabled="busy"
          class="ot-tip inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/75 hover:text-[var(--foreground)] active:scale-95 disabled:pointer-events-none disabled:opacity-45 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          data-tip="打开文件 ⌘O · 支持直接拖入"
          data-tip-align="end"
          aria-label="打开本地文件"
          @click="emit('pickFile')"
        >
          <FolderOpen class="h-[15px] w-[15px]" :stroke-width="1.5" />
        </button>
      </template>

      <button
        v-if="!rightDrawerOpen"
        type="button"
        class="ot-tip relative inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/75 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        data-tip="检视与活动 ⌘⇧\"
        data-tip-align="end"
        aria-label="打开检视与活动栏"
        @click="emit('toggleRightDrawer')"
      >
        <PanelRight class="h-[15px] w-[15px]" :stroke-width="1.5" />
        <span
          v-if="hasRunningTasks"
          class="absolute right-1 top-1 h-1.5 w-1.5 rounded-full bg-[var(--primary)] motion-safe:animate-pulse"
        />
      </button>
    </div>
  </header>
</template>
