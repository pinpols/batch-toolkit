<script setup lang="ts">
import { computed } from 'vue'
import {
  FileCheck2,
  FileSearch,
  GitCompareArrows,
  Monitor,
  Moon,
  Scissors,
  ShieldAlert,
  Sparkles,
  Sun,
  WifiOff,
} from 'lucide-vue-next'

import { useTheme } from '@/composables/useTheme'
import type { WorkbenchModule } from '@/types/toolkit'

defineProps<{
  activeModule: WorkbenchModule
}>()

const emit = defineEmits<{
  select: [module: WorkbenchModule]
}>()

const { mode, isDark, cycleThemeMode } = useTheme()

const brandIcon = computed(() =>
  isDark.value ? '/icons/otter-toolkit-dark.png' : '/icons/otter-toolkit-light.png',
)

const themeLabel = computed(() => {
  if (mode.value === 'dark') return '暗黑'
  if (mode.value === 'light') return '明亮'
  return '跟随系统'
})

const navItems: Array<{
  id: WorkbenchModule
  label: string
  hint: string
  icon: typeof FileSearch
}> = [
  { id: 'inspect', label: '文件预检', hint: '扫描 · 汇总 · 规则', icon: ShieldAlert },
  { id: 'sidecar', label: '.chk 验签', hint: 'v1 契约 · 目录到达', icon: FileCheck2 },
  { id: 'explore', label: '浏览与检索', hint: '跳行 · Tail · 搜索', icon: FileSearch },
  { id: 'transform', label: '清洗与分合', hint: '剥离 · 转码 · 分片', icon: Scissors },
  { id: 'reconcile', label: '离线对账', hint: '双文件主键差异', icon: GitCompareArrows },
  { id: 'maskMock', label: '脱敏与造数', hint: '合规脱敏 · 仿真注入', icon: Sparkles },
]
</script>

<template>
  <aside
    class="flex w-52 shrink-0 flex-col justify-between border-r border-[var(--border)] bg-[var(--card)] p-3"
  >
    <div class="flex flex-col gap-4">
      <div class="flex items-center gap-2.5 px-1.5 pt-0.5">
        <img :src="brandIcon" alt="OttoK" class="h-9 w-9 shrink-0 rounded-lg" />
        <div class="min-w-0">
          <div class="truncate text-sm font-semibold tracking-tight text-[var(--foreground)]">
            OttoK
          </div>
          <div class="truncate text-[11px] text-[var(--muted-foreground)]">
            OtterFlow 离线工具箱
          </div>
        </div>
      </div>

      <nav class="flex flex-col gap-1" aria-label="功能模块导航">
        <button
          v-for="item in navItems"
          :key="item.id"
          type="button"
          class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :class="
            activeModule === item.id
              ? 'bg-[var(--primary)]/12 text-[var(--primary)]'
              : 'text-[var(--foreground)] hover:bg-[var(--muted)]'
          "
          @click="emit('select', item.id)"
        >
          <component :is="item.icon" class="h-4 w-4 shrink-0" />
          <div class="min-w-0">
            <div class="truncate text-xs font-medium">{{ item.label }}</div>
            <div class="truncate text-[11px] text-[var(--muted-foreground)]">{{ item.hint }}</div>
          </div>
        </button>
      </nav>
    </div>

    <div class="flex flex-col gap-2 border-t border-[var(--border)] pt-3">
      <button
        type="button"
        class="flex w-full items-center justify-between rounded-lg border border-[var(--border)] bg-[var(--background)] px-2.5 py-1.5 text-xs text-[var(--foreground)] transition hover:bg-[var(--muted)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        :title="`当前主题：${themeLabel}（点击切换）`"
        @click="cycleThemeMode"
      >
        <span class="inline-flex items-center gap-1.5">
          <Moon v-if="mode === 'dark'" class="h-3.5 w-3.5" />
          <Sun v-else-if="mode === 'light'" class="h-3.5 w-3.5" />
          <Monitor v-else class="h-3.5 w-3.5" />
          <span>主题：{{ themeLabel }}</span>
        </span>
      </button>

      <div
        class="flex items-center justify-between px-1 text-[11px] text-[var(--muted-foreground)]"
      >
        <span class="inline-flex items-center gap-1">
          <WifiOff class="h-3 w-3" /> 纯离线零外联
        </span>
        <span class="font-mono tabular">v0.1.0</span>
      </div>
    </div>
  </aside>
</template>
