<script setup lang="ts">
import {
  FileSearch,
  FolderPen,
  GitCompareArrows,
  Moon,
  ScanSearch,
  Scissors,
  ScrollText,
  ShieldCheck,
  Sparkles,
  Sun,
  WifiOff,
  Workflow,
} from 'lucide-vue-next'

import { useTheme } from '@/composables/useTheme'
import type { WorkbenchModule } from '@/types/toolkit'

defineProps<{
  activeModule: WorkbenchModule
  runningModules?: Set<WorkbenchModule>
}>()

const emit = defineEmits<{
  select: [module: WorkbenchModule]
}>()

const { isDark, setThemeMode } = useTheme()

function toggleLightDark() {
  setThemeMode(isDark.value ? 'light' : 'dark')
}

interface NavItem {
  id: WorkbenchModule
  label: string
  shortcut: string
  icon: typeof FileSearch
}

const navGroups: Array<{ title: string; items: NavItem[] }> = [
  {
    title: '巡检与契约',
    items: [
      { id: 'inspect', label: '文件预检', shortcut: '⌘1', icon: ScanSearch },
      { id: 'sidecar', label: '清单验签', shortcut: '⌘2', icon: ShieldCheck },
      { id: 'explore', label: '浏览检索', shortcut: '⌘3', icon: FileSearch },
    ],
  },
  {
    title: '加工与对账',
    items: [
      { id: 'transform', label: '清洗转码', shortcut: '⌘4', icon: Scissors },
      { id: 'reconcile', label: '离线对账', shortcut: '⌘5', icon: GitCompareArrows },
      { id: 'maskMock', label: '脱敏造数', shortcut: '⌘6', icon: Sparkles },
    ],
  },
  {
    title: '运维与批量',
    items: [
      { id: 'recipe', label: '流程编排', shortcut: '⌘7', icon: Workflow },
      { id: 'logOps', label: '大日志分析', shortcut: '⌘8', icon: ScrollText },
      { id: 'rename', label: '批量重命名', shortcut: '⌘9', icon: FolderPen },
    ],
  },
]
</script>

<template>
  <aside
    class="flex h-full w-52 shrink-0 select-none flex-col justify-between bg-[var(--shell)] px-2.5 pb-2.5 pt-1"
  >
    <nav class="flex flex-col" aria-label="功能模块导航">
      <div
        v-for="(group, groupIdx) in navGroups"
        :key="group.title"
        class="flex flex-col"
        :class="groupIdx > 0 ? 'mt-3 pt-1' : ''"
      >
        <div
          class="px-2.5 pb-1.5 text-[11px] font-semibold tracking-wider text-[var(--muted-foreground)]"
        >
          {{ group.title }}
        </div>
        <div class="flex flex-col">
          <div v-for="(item, itemIdx) in group.items" :key="item.id" class="flex flex-col">
            <button
              type="button"
              class="group flex h-9 w-full cursor-pointer items-center gap-2.5 rounded-lg px-2 text-left text-[13px] transition duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
              :class="
                activeModule === item.id
                  ? 'bg-[var(--card)] font-medium text-[var(--foreground)] ring-1 ring-[var(--border)] dark:bg-[var(--muted)]'
                  : 'text-[var(--foreground)]/80 hover:bg-[var(--muted)]/60 hover:text-[var(--foreground)]'
              "
              :title="`${item.label} (${item.shortcut})`"
              @click="emit('select', item.id)"
            >
              <span
                class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition duration-150"
                :class="
                  activeModule === item.id
                    ? 'bg-[var(--primary)]/14 text-[var(--primary)]'
                    : 'text-[var(--muted-foreground)] group-hover:text-[var(--foreground)]'
                "
              >
                <component :is="item.icon" class="h-3.5 w-3.5" />
              </span>
              <span class="flex-1 truncate">{{ item.label }}</span>
              <span
                v-if="runningModules?.has(item.id)"
                class="inline-flex h-2 w-2 shrink-0 rounded-full bg-[var(--primary)] motion-safe:animate-pulse"
                title="后台任务运行中"
              />
              <span
                v-else
                class="font-mono text-[11px] text-[var(--muted-foreground)]/60 opacity-0 transition-opacity duration-150 group-hover:opacity-100"
              >
                {{ item.shortcut }}
              </span>
            </button>
            <div
              class="mx-2 my-0.5 h-px transition-opacity duration-150"
              :class="
                activeModule === item.id || group.items[itemIdx + 1]?.id === activeModule
                  ? 'bg-transparent'
                  : 'bg-[var(--border)]/60'
              "
            />
          </div>
        </div>
      </div>
    </nav>

    <div
      class="flex items-center justify-between border-t border-[var(--border)]/60 px-1.5 pt-2.5 text-[11px] text-[var(--muted-foreground)]"
    >
      <div class="flex items-center gap-2">
        <img
          src="/icons/otter-toolkit-light.png"
          alt="OttoK"
          class="h-5 w-5 rounded-md dark:hidden"
        />
        <img
          src="/icons/otter-toolkit-dark.png"
          alt="OttoK"
          class="hidden h-5 w-5 rounded-md dark:block"
        />
        <span class="font-medium text-[var(--foreground)]">OttoK</span>
        <span
          class="inline-flex items-center gap-1 font-mono tabular opacity-80"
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
