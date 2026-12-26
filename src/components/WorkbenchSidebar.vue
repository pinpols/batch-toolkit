<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import {
  ChevronRight,
  Cloud,
  FileSearch,
  FolderPen,
  GitCompareArrows,
  History,
  Moon,
  ScanSearch,
  Scissors,
  ScrollText,
  Search,
  Settings,
  ShieldCheck,
  Sparkles,
  Sun,
  Workflow,
} from 'lucide-vue-next'

import { useTheme } from '@/composables/useTheme'
import type { WorkbenchModule } from '@/types/toolkit'

defineProps<{
  activeModule: WorkbenchModule
  runningModules?: Set<WorkbenchModule>
  recentFiles?: string[]
  platformConnected?: boolean
  platformUserLabel?: string
}>()

const emit = defineEmits<{
  select: [module: WorkbenchModule]
  openPalette: []
  selectRecent: [path: string]
  clearRecent: []
  openPlatform: []
  openSettings: []
}>()

const { isDark, setThemeMode } = useTheme()
const recentOpen = ref(false)
const recentRef = ref<HTMLElement | null>(null)

const COLLAPSED_GROUPS_KEY = 'ottok.sidebar.collapsedGroups'

function loadCollapsedGroups(): Set<string> {
  try {
    const raw = window.localStorage.getItem(COLLAPSED_GROUPS_KEY)
    if (!raw) return new Set()
    const parsed: unknown = JSON.parse(raw)
    return Array.isArray(parsed)
      ? new Set(parsed.filter((x): x is string => typeof x === 'string'))
      : new Set()
  } catch {
    return new Set()
  }
}

const collapsedGroups = ref<Set<string>>(loadCollapsedGroups())

function toggleGroup(title: string) {
  const next = new Set(collapsedGroups.value)
  if (next.has(title)) next.delete(title)
  else next.add(title)
  collapsedGroups.value = next
  try {
    window.localStorage.setItem(COLLAPSED_GROUPS_KEY, JSON.stringify([...next]))
  } catch {
    // 忽略受限环境存储异常
  }
}

function groupHasRunning(items: NavItem[], running?: Set<WorkbenchModule>): boolean {
  return Boolean(running && items.some((i) => running.has(i.id)))
}

function handleDocClick(event: MouseEvent) {
  if (recentOpen.value && recentRef.value && !recentRef.value.contains(event.target as Node)) {
    recentOpen.value = false
  }
}

onMounted(() => document.addEventListener('mousedown', handleDocClick))
onUnmounted(() => document.removeEventListener('mousedown', handleDocClick))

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
    class="flex h-full w-52 shrink-0 select-none flex-col justify-between bg-[var(--shell)] pb-2.5"
  >
    <div>
      <!-- 侧栏顶部 48px 原生拖拽区：左侧留白给常驻折叠按钮，右侧放搜索与最近文件 -->
      <div
        data-tauri-drag-region
        class="flex h-12 shrink-0 items-center justify-end pl-[114px] pr-2.5"
      >
        <div class="flex items-center gap-0.5">
          <button
            type="button"
            class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            data-tip="命令面板 ⌘K"
            data-tip-align="end"
            aria-label="命令面板"
            @click="emit('openPalette')"
          >
            <Search class="h-[15px] w-[15px]" :stroke-width="1.5" />
          </button>

          <div v-if="recentFiles && recentFiles.length > 0" ref="recentRef" class="relative">
            <button
              type="button"
              class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
              data-tip="最近文件"
              data-tip-align="end"
              aria-label="最近打开的文件"
              @click="recentOpen = !recentOpen"
            >
              <History class="h-[15px] w-[15px]" :stroke-width="1.5" />
            </button>
            <div
              v-if="recentOpen"
              class="absolute left-0 top-9 z-30 w-80 rounded-xl border border-[var(--border)] bg-[var(--card)] p-1.5 shadow-lg"
            >
              <div class="flex items-center justify-between px-2 py-1">
                <span class="text-[11px] font-medium text-[var(--muted-foreground)]">
                  最近打开的文件
                </span>
                <button
                  type="button"
                  class="cursor-pointer rounded px-1.5 py-0.5 text-[11px] text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
                  @click="
                    () => {
                      recentOpen = false
                      emit('clearRecent')
                    }
                  "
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
                @click="
                  () => {
                    recentOpen = false
                    emit('selectRecent', item)
                  }
                "
              >
                <span class="truncate font-mono text-[11px] font-medium text-[var(--foreground)]">
                  {{ item.split(/[\\/]/).pop() || item }}
                </span>
              </button>
            </div>
          </div>
        </div>
      </div>

      <nav class="flex flex-col px-2.5 pt-1" aria-label="功能模块导航">
        <div
          v-for="(group, groupIdx) in navGroups"
          :key="group.title"
          class="flex flex-col"
          :class="groupIdx > 0 ? 'mt-2.5' : ''"
        >
          <button
            type="button"
            class="group flex h-7 w-full cursor-pointer items-center justify-between rounded-md px-2 text-left text-[11px] font-semibold tracking-wide text-[var(--muted-foreground)]/90 transition hover:bg-[var(--muted)]/50 hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            :aria-expanded="!collapsedGroups.has(group.title)"
            @click="toggleGroup(group.title)"
          >
            <span class="flex items-center gap-1.5">
              <span>{{ group.title }}</span>
              <span
                v-if="
                  collapsedGroups.has(group.title) && groupHasRunning(group.items, runningModules)
                "
                class="inline-flex h-1.5 w-1.5 rounded-full bg-[var(--primary)] motion-safe:animate-pulse"
                title="该分组有后台任务运行中"
              />
            </span>
            <ChevronRight
              class="h-3.5 w-3.5 text-[var(--muted-foreground)]/60 transition-transform duration-180 ease-out group-hover:text-[var(--muted-foreground)] motion-reduce:transition-none"
              :class="collapsedGroups.has(group.title) ? 'rotate-0' : 'rotate-90'"
              :stroke-width="1.6"
            />
          </button>

          <div
            class="grid transition-[grid-template-rows,opacity] duration-180 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none"
            :class="
              collapsedGroups.has(group.title)
                ? 'grid-rows-[0fr] opacity-0'
                : 'mt-0.5 grid-rows-[1fr] opacity-100'
            "
          >
            <div class="overflow-hidden">
              <div class="flex flex-col gap-0.5">
                <button
                  v-for="item in group.items"
                  :key="item.id"
                  type="button"
                  class="group flex h-8 w-full cursor-pointer items-center gap-2.5 rounded-lg pl-3.5 pr-2 text-left text-[13px] transition duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                  :class="
                    activeModule === item.id
                      ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-2xs dark:bg-[var(--muted)]'
                      : 'font-normal text-[var(--foreground)]/78 hover:bg-[var(--muted)]/55 hover:text-[var(--foreground)]'
                  "
                  :title="`${item.label} (${item.shortcut})`"
                  @click="emit('select', item.id)"
                >
                  <component
                    :is="item.icon"
                    class="h-[15px] w-[15px] shrink-0 transition duration-150"
                    :stroke-width="1.6"
                    :class="
                      activeModule === item.id
                        ? 'text-[var(--primary)]'
                        : 'text-[var(--muted-foreground)] group-hover:text-[var(--foreground)]'
                    "
                  />
                  <span class="flex-1 truncate">{{ item.label }}</span>
                  <span
                    v-if="runningModules?.has(item.id)"
                    class="inline-flex h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--primary)] motion-safe:animate-pulse"
                    title="后台任务运行中"
                  />
                  <span
                    v-else
                    class="font-mono text-[11px] text-[var(--muted-foreground)]/55 opacity-0 transition-opacity duration-150 group-hover:opacity-100"
                  >
                    {{ item.shortcut }}
                  </span>
                </button>
              </div>
            </div>
          </div>
        </div>
      </nav>
    </div>

    <div
      class="flex items-center justify-between px-4 pt-2 text-[12px] text-[var(--muted-foreground)]"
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
      </div>

      <div class="flex items-center gap-0.5">
        <button
          type="button"
          class="ot-tip relative inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md transition duration-150 active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :class="
            platformConnected
              ? 'text-[var(--success)] hover:bg-[var(--success)]/12'
              : 'text-[var(--muted-foreground)] hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)]'
          "
          :data-tip="
            platformConnected ? `已连接 ${platformUserLabel || 'OtterFlow'}` : 'OtterFlow 平台'
          "
          data-tip-pos="top"
          data-tip-align="end"
          aria-label="OtterFlow 平台"
          @click="emit('openPlatform')"
        >
          <Cloud class="h-[15px] w-[15px]" :stroke-width="1.5" />
          <span
            v-if="platformConnected"
            class="absolute right-1 top-1 h-1.5 w-1.5 rounded-full bg-[var(--success)]"
          />
        </button>

        <button
          type="button"
          class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition duration-150 hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :data-tip="isDark ? '切换明亮' : '切换暗黑'"
          data-tip-pos="top"
          data-tip-align="end"
          :aria-label="isDark ? '切换为明亮模式' : '切换为暗黑模式'"
          @click="toggleLightDark"
        >
          <Sun v-if="isDark" class="h-[15px] w-[15px]" :stroke-width="1.5" />
          <Moon v-else class="h-[15px] w-[15px]" :stroke-width="1.5" />
        </button>

        <button
          type="button"
          class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition duration-150 hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          data-tip="设置 ⌘,"
          data-tip-pos="top"
          data-tip-align="end"
          aria-label="设置"
          @click="emit('openSettings')"
        >
          <Settings class="h-[15px] w-[15px]" :stroke-width="1.5" />
        </button>
      </div>
    </div>
  </aside>
</template>
