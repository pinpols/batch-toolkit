<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import {
  Check,
  ClipboardList,
  Cloud,
  CloudOff,
  Copy,
  ExternalLink,
  FolderOpen,
  HelpCircle,
  History,
  PanelLeft,
  Search,
  Settings,
  X,
} from 'lucide-vue-next'

import { formatBytes } from '@/lib/format'
import type { FileSniffResult } from '@/types/toolkit'

const props = defineProps<{
  sidebarOpen: boolean
  activeTitle: string
  filePath: string
  sniff: FileSniffResult | null
  busy: boolean
  recentFiles: string[]
  platformConnected?: boolean
  platformUserLabel?: string
}>()

const emit = defineEmits<{
  toggleSidebar: []
  pickFile: []
  selectRecent: [path: string]
  clearRecent: []
  clearFile: []
  openPalette: []
  openPlatform: []
  openHistory: []
  openSettings: []
  openTips: []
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
  <!-- 统一 macOS 原生一体式顶栏：内容区 28px 居中对齐 y=14px 红绿灯中轴 -->
  <header data-tauri-drag-region class="flex h-9 shrink-0 items-start">
    <div
      data-tauri-drag-region
      class="flex h-7 shrink-0 items-center gap-1 pl-[76px] pr-2"
      :class="sidebarOpen ? 'w-52' : 'w-auto'"
    >
      <button
        type="button"
        class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        :title="sidebarOpen ? '收起侧栏 (⌘\\)' : '展开侧栏 (⌘\\)'"
        :aria-label="sidebarOpen ? '收起侧栏' : '展开侧栏'"
        @click="emit('toggleSidebar')"
      >
        <PanelLeft class="h-4 w-4" />
      </button>

      <button
        type="button"
        :disabled="busy"
        class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] active:scale-95 disabled:pointer-events-none disabled:opacity-45 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        title="打开本地文件 (⌘O)"
        aria-label="打开本地文件"
        @click="emit('pickFile')"
      >
        <FolderOpen class="h-4 w-4" />
      </button>

      <button
        type="button"
        class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        title="快速搜索命令与文件 (⌘K)"
        aria-label="快速搜索命令与文件"
        @click="emit('openPalette')"
      >
        <Search class="h-4 w-4" />
      </button>

      <div v-if="recentFiles.length > 0" ref="recentMenuRef" class="relative">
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
          class="absolute left-0 top-8 z-30 w-80 rounded-xl border border-[var(--border)] bg-[var(--card)] p-1.5 shadow-lg"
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
            type="button"
            class="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
            title="在访达 / 资源管理器中显示"
            @click="emit('revealFile', filePath)"
          >
            <ExternalLink class="h-3 w-3" />
          </button>
          <button
            type="button"
            class="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
            :title="copiedPath ? '已复制路径' : '复制绝对路径'"
            @click="copyCurrentPath"
          >
            <Check v-if="copiedPath" class="h-3 w-3 text-[var(--success)]" />
            <Copy v-else class="h-3 w-3" />
          </button>
          <button
            v-if="!busy"
            type="button"
            class="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
            title="关闭当前文件"
            @click="emit('clearFile')"
          >
            <X class="h-3 w-3" />
          </button>
        </div>

        <button
          type="button"
          class="relative inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full transition active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :class="
            platformConnected
              ? 'text-[var(--success)] hover:bg-[var(--success)]/12'
              : 'text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]'
          "
          :title="
            platformConnected
              ? `已连接 OtterFlow 平台 (${platformUserLabel || ''})`
              : '纯离线模式 · 点击可选择连接 OtterFlow 平台'
          "
          aria-label="OtterFlow 平台联动"
          @click="emit('openPlatform')"
        >
          <Cloud v-if="platformConnected" class="h-4 w-4" />
          <CloudOff v-else class="h-4 w-4" />
          <span
            v-if="platformConnected"
            class="absolute right-1 top-1 h-1.5 w-1.5 rounded-full bg-[var(--success)]"
          />
        </button>

        <button
          type="button"
          class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          title="任务执行历史"
          aria-label="任务执行历史"
          @click="emit('openHistory')"
        >
          <ClipboardList class="h-4 w-4" />
        </button>

        <button
          type="button"
          class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          title="偏好设置与系统维护 (⌘,)"
          aria-label="偏好设置"
          @click="emit('openSettings')"
        >
          <Settings class="h-4 w-4" />
        </button>

        <button
          type="button"
          class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          title="快捷键与常用命令速查"
          aria-label="快捷键与常用命令速查"
          @click="emit('openTips')"
        >
          <HelpCircle class="h-4 w-4" />
        </button>
      </div>
    </div>
  </header>
</template>
