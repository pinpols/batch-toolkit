<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import {
  FileSearch,
  FolderOpen,
  FolderPen,
  GitCompareArrows,
  History,
  Moon,
  PanelLeft,
  ScanSearch,
  Scissors,
  ScrollText,
  Search,
  ShieldCheck,
  Sparkles,
  Sun,
  Workflow,
} from 'lucide-vue-next'

import type { WorkbenchModule } from '@/types/toolkit'

export interface PaletteAction {
  id: string
  group: string
  label: string
  hint?: string
  shortcut?: string
  icon: typeof Search
  run: () => void
}

const props = defineProps<{
  open: boolean
  isDark: boolean
  recentFiles: string[]
}>()

const emit = defineEmits<{
  close: []
  selectModule: [module: WorkbenchModule]
  pickFile: []
  selectRecent: [path: string]
  toggleSidebar: []
  toggleTheme: []
}>()

const query = ref('')
const activeIndex = ref(0)
const inputRef = ref<HTMLInputElement | null>(null)

const allActions = computed<PaletteAction[]>(() => {
  const base: PaletteAction[] = [
    {
      id: 'mod-inspect',
      group: '功能模块',
      label: '文件预检',
      hint: '格式体检、规则模板、列级统计、整目录检查',
      shortcut: '⌘1',
      icon: ScanSearch,
      run: () => emit('selectModule', 'inspect'),
    },
    {
      id: 'mod-sidecar',
      group: '功能模块',
      label: '清单验签',
      hint: '.chk 校验清单生成、核验与目录批量检查',
      shortcut: '⌘2',
      icon: ShieldCheck,
      run: () => emit('selectModule', 'sidecar'),
    },
    {
      id: 'mod-explore',
      group: '功能模块',
      label: '浏览检索',
      hint: '大文件秒开跳行、跳到末尾、定长标尺、全文搜索',
      shortcut: '⌘3',
      icon: FileSearch,
      run: () => emit('selectModule', 'explore'),
    },
    {
      id: 'mod-transform',
      group: '功能模块',
      label: '清洗转码',
      hint: '异常行分离、清理 BOM/换行、拆合并、编码转换、.gz 压解压',
      shortcut: '⌘4',
      icon: Scissors,
      run: () => emit('selectModule', 'transform'),
    },
    {
      id: 'mod-reconcile',
      group: '功能模块',
      label: '离线对账',
      hint: '双文件主键对比、跳过列与金额误差核对',
      shortcut: '⌘5',
      icon: GitCompareArrows,
      run: () => emit('selectModule', 'reconcile'),
    },
    {
      id: 'mod-maskmock',
      group: '功能模块',
      label: '脱敏造数',
      hint: '本地隐私脱敏、审计摘要导出与测试样本生成',
      shortcut: '⌘6',
      icon: Sparkles,
      run: () => emit('selectModule', 'maskMock'),
    },
    {
      id: 'mod-recipe',
      group: '功能模块',
      label: '流程编排 & 定时推演',
      hint: '多步自动处理流程与 Cron / 批处理窗口推演',
      shortcut: '⌘7',
      icon: Workflow,
      run: () => emit('selectModule', 'recipe'),
    },
    {
      id: 'mod-logops',
      group: '功能模块',
      label: '大日志分析',
      hint: '分钟级 ERROR 尖峰、多行异常栈 TOP-N、时间窗二分切片与 TraceId 抽丝',
      shortcut: '⌘8',
      icon: ScrollText,
      run: () => emit('selectModule', 'logOps'),
    },
    {
      id: 'mod-rename',
      group: '功能模块',
      label: '批量重命名',
      hint: '模板/正则批量重命名、Dry-Run 冲突预览与一键撤销',
      shortcut: '⌘9',
      icon: FolderPen,
      run: () => emit('selectModule', 'rename'),
    },
    {
      id: 'act-open',
      group: '快捷操作',
      label: '打开本地文件',
      hint: '选择 CSV、定长、.gz、JSONL 或 .chk 文件',
      shortcut: '⌘O',
      icon: FolderOpen,
      run: () => emit('pickFile'),
    },
    {
      id: 'act-theme',
      group: '快捷操作',
      label: props.isDark ? '切换为明亮模式' : '切换为暗黑模式',
      shortcut: '⌘⇧D',
      icon: props.isDark ? Sun : Moon,
      run: () => emit('toggleTheme'),
    },
    {
      id: 'act-sidebar',
      group: '快捷操作',
      label: '收起 / 展开左侧导航栏',
      shortcut: '⌘\\',
      icon: PanelLeft,
      run: () => emit('toggleSidebar'),
    },
  ]

  const recents: PaletteAction[] = props.recentFiles.map((p, idx) => ({
    id: `recent-${idx}`,
    group: '最近打开的文件',
    label: p.split(/[\\/]/).pop() || p,
    hint: p,
    icon: History,
    run: () => emit('selectRecent', p),
  }))

  return [...base, ...recents]
})

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase()
  if (!q) return allActions.value
  return allActions.value.filter(
    (a) =>
      a.label.toLowerCase().includes(q) ||
      (a.hint && a.hint.toLowerCase().includes(q)) ||
      a.group.toLowerCase().includes(q),
  )
})

watch(
  () => props.open,
  async (isOpen) => {
    if (isOpen) {
      query.value = ''
      activeIndex.value = 0
      await nextTick()
      inputRef.value?.focus()
    }
  },
)

watch(filtered, () => {
  activeIndex.value = 0
})

function executeItem(item: PaletteAction) {
  emit('close')
  item.run()
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    emit('close')
  } else if (event.key === 'ArrowDown') {
    event.preventDefault()
    if (filtered.value.length > 0) {
      activeIndex.value = (activeIndex.value + 1) % filtered.value.length
    }
  } else if (event.key === 'ArrowUp') {
    event.preventDefault()
    if (filtered.value.length > 0) {
      activeIndex.value = (activeIndex.value - 1 + filtered.value.length) % filtered.value.length
    }
  } else if (event.key === 'Enter') {
    event.preventDefault()
    const target = filtered.value[activeIndex.value]
    if (target) executeItem(target)
  }
}
</script>

<template>
  <Transition name="overlay-fade">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-start justify-center bg-black/35 px-4 pt-20 backdrop-blur-xs"
      @mousedown.self="emit('close')"
    >
      <div
        class="w-full max-w-lg overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl"
        @keydown="handleKeydown"
      >
        <div class="flex items-center gap-2.5 border-b border-[var(--border)] px-3.5 py-2.5">
          <Search class="h-4 w-4 shrink-0 text-[var(--muted-foreground)]" />
          <input
            ref="inputRef"
            v-model="query"
            type="text"
            class="flex-1 rounded-md bg-transparent px-1 py-0.5 text-xs text-[var(--foreground)] placeholder:text-[var(--muted-foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/30"
            placeholder="搜索功能、快捷操作或最近打开的文件…"
          />
          <kbd
            class="rounded border border-[var(--border)] bg-[var(--muted)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--muted-foreground)]"
          >
            Esc
          </kbd>
        </div>

        <div class="max-h-80 overflow-y-auto p-1.5">
          <div
            v-if="filtered.length === 0"
            class="py-8 text-center text-xs text-[var(--muted-foreground)]"
          >
            没有找到匹配的命令或文件
          </div>
          <button
            v-for="(item, idx) in filtered"
            :key="item.id"
            type="button"
            class="flex w-full cursor-pointer items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left transition"
            :class="
              idx === activeIndex
                ? 'bg-[var(--muted)] text-[var(--foreground)]'
                : 'text-[var(--foreground)]/85 hover:bg-[var(--muted)]/60'
            "
            @mouseenter="activeIndex = idx"
            @click="executeItem(item)"
          >
            <div class="flex min-w-0 items-center gap-2.5">
              <span
                class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[var(--primary)]/12 text-[var(--primary)]"
              >
                <component :is="item.icon" class="h-3.5 w-3.5" />
              </span>
              <div class="min-w-0">
                <div class="truncate text-xs font-medium">{{ item.label }}</div>
                <div v-if="item.hint" class="truncate text-[11px] text-[var(--muted-foreground)]">
                  {{ item.hint }}
                </div>
              </div>
            </div>
            <span
              v-if="item.shortcut"
              class="shrink-0 font-mono text-[11px] text-[var(--muted-foreground)]"
            >
              {{ item.shortcut }}
            </span>
          </button>
        </div>
      </div>
    </div>
  </Transition>
</template>
