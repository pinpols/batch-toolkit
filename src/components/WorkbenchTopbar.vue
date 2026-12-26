<script setup lang="ts">
import { ref } from 'vue'
import { Check, Copy, ExternalLink, FolderOpen, PanelRight, X } from 'lucide-vue-next'

import { formatBytes } from '@/lib/format'
import type { FileSniffResult } from '@/types/toolkit'

const props = defineProps<{
  sidebarOpen: boolean
  rightDrawerOpen: boolean
  hasRunningTasks?: boolean
  activeGroup: string
  activeTitle: string
  filePath: string
  sniff: FileSniffResult | null
  busy: boolean
  showFileSlot?: boolean
}>()

const emit = defineEmits<{
  pickFile: []
  clearFile: []
  toggleRightDrawer: []
  revealFile: [path: string]
  notify: [kind: 'info' | 'error', message: string]
}>()

const copiedPath = ref(false)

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
</script>

<template>
  <!-- 右侧圆角画布内嵌单层 40px 顶栏（右侧栏展开时自动浮现 1px 底线与右侧栏贯通，收起时隐藏保持无界感） -->
  <header
    data-tauri-drag-region
    class="flex h-10 shrink-0 items-center justify-between gap-4 border-b bg-[var(--canvas)] pr-4 transition-[padding-left,border-color] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none"
    :class="[
      sidebarOpen ? 'pl-5' : 'pl-[204px]',
      rightDrawerOpen ? 'border-[var(--border)]/50' : 'border-transparent',
    ]"
  >
    <div data-tauri-drag-region class="flex min-w-0 items-center gap-1.5">
      <h1
        data-tauri-drag-region
        class="flex min-w-0 items-center gap-1.5 truncate text-sm tracking-tight"
      >
        <span class="shrink-0 font-normal text-[var(--muted-foreground)]">{{ activeGroup }}</span>
        <span class="shrink-0 text-[var(--muted-foreground)]/45">/</span>
        <span class="truncate font-medium text-[var(--foreground)]">{{ activeTitle }}</span>
      </h1>
    </div>

    <div class="flex min-w-0 items-center gap-2">
      <!-- 全局统一文件上下文槽：纯目录模块（如批量重命名）自动隐藏 -->
      <template v-if="showFileSlot !== false">
        <div
          v-if="filePath"
          class="flex h-7 max-w-md items-center gap-1.5 rounded-lg bg-[var(--muted)]/60 px-2.5 text-xs transition hover:bg-[var(--muted)]/85"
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
        data-tip="任务活动 ⌘⇧\"
        data-tip-align="end"
        aria-label="打开任务活动栏"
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
