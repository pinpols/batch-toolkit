<script setup lang="ts">
import { computed } from 'vue'
import {
  FileSearch,
  GitCompareArrows,
  Moon,
  Plus,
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
  busy: boolean
}>()

const emit = defineEmits<{
  select: [module: WorkbenchModule]
  pickFile: []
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
  icon: typeof FileSearch
}

const navGroups: Array<{ title: string; items: NavItem[] }> = [
  {
    title: '预检与排障',
    items: [
      { id: 'inspect', label: '文件预检', icon: ScanSearch },
      { id: 'sidecar', label: '.chk 验签', icon: ShieldCheck },
      { id: 'explore', label: '浏览与检索', icon: FileSearch },
    ],
  },
  {
    title: '加工与对账',
    items: [
      { id: 'transform', label: '清洗与分合', icon: Scissors },
      { id: 'reconcile', label: '离线对账', icon: GitCompareArrows },
      { id: 'maskMock', label: '脱敏与造数', icon: Sparkles },
    ],
  },
]
</script>

<template>
  <aside
    class="flex h-full w-56 shrink-0 select-none flex-col justify-between bg-[var(--shell)] px-2.5 pb-3 pt-1"
  >
    <div class="flex flex-col gap-4">
      <button
        type="button"
        :disabled="busy"
        class="flex h-9 w-full cursor-pointer items-center gap-2 rounded-lg border border-[var(--border)] bg-[var(--canvas)]/70 px-3 text-[13px] font-medium text-[var(--foreground)] transition duration-150 hover:bg-[var(--card)] active:scale-[0.99] disabled:pointer-events-none disabled:opacity-45 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        @click="emit('pickFile')"
      >
        <Plus class="h-4 w-4 text-[var(--muted-foreground)]" />
        <span>打开本地文件</span>
      </button>

      <nav class="flex flex-col gap-4" aria-label="功能模块导航">
        <div v-for="group in navGroups" :key="group.title" class="flex flex-col gap-0.5">
          <div
            class="px-2.5 pb-1 text-[11px] font-medium tracking-wide text-[var(--muted-foreground)]/75"
          >
            {{ group.title }}
          </div>
          <button
            v-for="item in group.items"
            :key="item.id"
            type="button"
            class="flex h-8 w-full cursor-pointer items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] transition duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            :class="
              activeModule === item.id
                ? 'bg-[var(--muted)] font-medium text-[var(--foreground)]'
                : 'text-[var(--muted-foreground)] hover:bg-[var(--muted)]/55 hover:text-[var(--foreground)]'
            "
            @click="emit('select', item.id)"
          >
            <component
              :is="item.icon"
              class="h-4 w-4 shrink-0"
              :class="
                activeModule === item.id
                  ? 'text-[var(--primary)]'
                  : 'text-[var(--muted-foreground)]'
              "
            />
            <span class="truncate">{{ item.label }}</span>
          </button>
        </div>
      </nav>
    </div>

    <div
      class="flex items-center justify-between px-1.5 pt-2 text-[11px] text-[var(--muted-foreground)]"
    >
      <div class="flex items-center gap-2">
        <img :src="brandIcon" alt="OttoK" class="h-5 w-5 rounded-md" />
        <span class="font-medium text-[var(--foreground)]">OttoK</span>
        <span
          class="inline-flex items-center gap-1 font-mono tabular opacity-75"
          title="纯离线零外联"
        >
          <WifiOff class="h-3 w-3" /> v0.1.0
        </span>
      </div>

      <button
        type="button"
        class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[var(--muted-foreground)] transition duration-150 hover:bg-[var(--muted)] hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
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
