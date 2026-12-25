<script setup lang="ts">
import { computed } from 'vue'
import {
  FileSearch,
  GitCompareArrows,
  Moon,
  ScanSearch,
  Scissors,
  ShieldCheck,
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

const { isDark, setThemeMode } = useTheme()

const brandIcon = computed(() =>
  isDark.value ? '/icons/otter-toolkit-dark.png' : '/icons/otter-toolkit-light.png',
)

function toggleLightDark() {
  setThemeMode(isDark.value ? 'light' : 'dark')
}

interface NavItem {
  id: WorkbenchModule
  label: string
  hint: string
  icon: typeof FileSearch
}

const navGroups: Array<{ title: string; items: NavItem[] }> = [
  {
    title: '预检与排障',
    items: [
      { id: 'inspect', label: '文件预检', hint: '扫描 · 汇总 · 规则', icon: ScanSearch },
      { id: 'sidecar', label: '.chk 验签', hint: 'v1 契约 · 目录到达', icon: ShieldCheck },
      { id: 'explore', label: '浏览与检索', hint: '跳行 · Tail · 搜索', icon: FileSearch },
    ],
  },
  {
    title: '加工与对账',
    items: [
      { id: 'transform', label: '清洗与分合', hint: '剥离 · 转码 · 分片', icon: Scissors },
      { id: 'reconcile', label: '离线对账', hint: '双文件主键差异', icon: GitCompareArrows },
      { id: 'maskMock', label: '脱敏与造数', hint: '合规脱敏 · 仿真注入', icon: Sparkles },
    ],
  },
]
</script>

<template>
  <aside
    class="flex h-screen w-56 shrink-0 select-none flex-col justify-between border-r border-[var(--border)] bg-[var(--card)] px-3 py-3.5"
  >
    <div class="flex flex-col gap-4">
      <div class="flex items-center gap-2.5 border-b border-[var(--border)]/70 px-1.5 pb-3.5">
        <img :src="brandIcon" alt="OttoK" class="h-9 w-9 shrink-0 rounded-lg" />
        <div class="min-w-0">
          <div class="truncate text-sm font-semibold tracking-tight text-[var(--foreground)]">
            OttoK
          </div>
          <div class="truncate text-[11px] text-[var(--muted-foreground)]">离线大文件工具箱</div>
        </div>
      </div>

      <nav class="flex flex-col gap-3.5" aria-label="功能模块导航">
        <div v-for="group in navGroups" :key="group.title" class="flex flex-col gap-1">
          <div
            class="px-2 pb-0.5 text-[11px] font-medium tracking-wide text-[var(--muted-foreground)]/80"
          >
            {{ group.title }}
          </div>
          <div class="flex flex-col divide-y divide-[var(--border)]/50">
            <div v-for="item in group.items" :key="item.id" class="py-0.5 first:pt-0 last:pb-0">
              <button
                type="button"
                class="group relative flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-2 py-2 text-left transition duration-150 active:scale-[0.99] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                :class="
                  activeModule === item.id
                    ? 'bg-[var(--primary)]/12 text-[var(--primary)]'
                    : 'text-[var(--foreground)] hover:bg-[var(--muted)]/75'
                "
                @click="emit('select', item.id)"
              >
                <span
                  class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg transition duration-150"
                  :class="
                    activeModule === item.id
                      ? 'bg-[var(--primary)] text-white shadow-xs'
                      : 'bg-[var(--muted)] text-[var(--muted-foreground)] group-hover:text-[var(--foreground)]'
                  "
                >
                  <component :is="item.icon" class="h-3.5 w-3.5" />
                </span>
                <div class="min-w-0 flex-1">
                  <div class="truncate text-[13px] font-medium leading-tight">
                    {{ item.label }}
                  </div>
                  <div class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                    {{ item.hint }}
                  </div>
                </div>
              </button>
            </div>
          </div>
        </div>
      </nav>
    </div>

    <div
      class="flex items-center justify-between border-t border-[var(--border)] pt-3 text-[11px] text-[var(--muted-foreground)]"
    >
      <span class="inline-flex items-center gap-1.5 px-1" title="纯离线零外联">
        <WifiOff class="h-3.5 w-3.5" />
        <span class="font-mono tabular">v0.1.0</span>
      </span>

      <button
        type="button"
        class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg border border-[var(--border)] bg-[var(--background)] text-[var(--foreground)] transition duration-150 hover:bg-[var(--muted)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        :title="isDark ? '单击切换为明亮模式' : '单击切换为暗黑模式'"
        :aria-label="isDark ? '切换为明亮模式' : '切换为暗黑模式'"
        @click="toggleLightDark"
      >
        <Sun v-if="isDark" class="h-3.5 w-3.5" />
        <Moon v-else class="h-3.5 w-3.5" />
      </button>
    </div>
  </aside>
</template>
