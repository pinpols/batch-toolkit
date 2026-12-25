<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  ArrowDownToLine,
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  Search,
  Table2,
  Terminal,
} from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { formatDuration, parseDelimitedRow } from '@/lib/format'
import { createTaskId, pickSavePath, previewLines, previewTail, searchFile } from '@/lib/ipc'
import type { FilePreview, FileSearchReport, TaskProgress } from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  delimiter: string
  highlightLine: number | null
  busy: boolean
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string]
  taskProgress: [progress: TaskProgress]
  taskEnd: []
  notify: [kind: 'info' | 'error', message: string]
}>()

const startLine = ref(1)
const pageSize = ref(50)
const viewMode = ref<'raw' | 'table'>('raw')
const preview = ref<FilePreview | null>(null)
const activeHighlight = ref<number | null>(null)

const searchQuery = ref('')
const searchCol = ref('')
const caseSensitive = ref(false)
const searchReport = ref<FileSearchReport | null>(null)

const tableRows = computed(() => {
  if (!preview.value) return []
  return preview.value.lines.map((line, idx) => ({
    lineNumber: preview.value!.startLine + idx,
    cells: parseDelimitedRow(line, props.delimiter || ',', true),
  }))
})

const maxTableCols = computed(() =>
  tableRows.value.reduce((max, row) => Math.max(max, row.cells.length), 0),
)

async function loadPage(targetStart: number, highlight: number | null = null) {
  if (!props.filePath) return
  try {
    const safeStart = Math.max(1, targetStart)
    startLine.value = safeStart
    activeHighlight.value = highlight
    preview.value = await previewLines(props.filePath, safeStart, pageSize.value)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function loadTail() {
  if (!props.filePath) return
  try {
    activeHighlight.value = null
    preview.value = await previewTail(props.filePath, pageSize.value)
    startLine.value = preview.value.startLine
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function runSearch(withExport = false) {
  if (!props.filePath || !searchQuery.value.trim() || props.busy) return
  let exportPath: string | null = null
  if (withExport) {
    exportPath = await pickSavePath('search-matches.txt')
    if (!exportPath) return
  }
  const taskId = createTaskId('search')
  emit('taskStart', taskId, '正在流式检索大文件…')
  try {
    const col = searchCol.value.trim() ? Number(searchCol.value.trim()) : null
    searchReport.value = await searchFile(
      taskId,
      props.filePath,
      {
        query: searchQuery.value,
        caseSensitive: caseSensitive.value,
        columnIndex: col !== null && col >= 0 ? col : null,
        delimiter: props.delimiter || ',',
        csvQuoted: true,
        maxMatches: 100,
        exportPath,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `检索完成：命中 ${searchReport.value.totalMatches.toLocaleString()} 行（耗时 ${formatDuration(searchReport.value.elapsedMs)}）`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

watch(
  () => props.filePath,
  (next) => {
    if (next) {
      void loadPage(1, null)
    }
  },
  { immediate: true },
)

watch(
  () => props.highlightLine,
  (line) => {
    if (line && props.filePath) {
      void loadPage(Math.max(1, line - 5), line)
    }
  },
)
</script>

<template>
  <div class="flex flex-col gap-4">
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <label class="inline-flex items-center gap-1.5 text-xs text-[var(--muted-foreground)]">
            <span>起始行</span>
            <input
              v-model.number="startLine"
              type="number"
              min="1"
              class="w-24 rounded-lg border border-[var(--border)] bg-transparent px-2 py-1 font-mono text-xs tabular text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            />
          </label>
          <UiButton size="sm" :disabled="!filePath" @click="loadPage(startLine, null)">
            跳转
          </UiButton>
          <UiButton
            size="sm"
            :disabled="!filePath || startLine <= 1"
            @click="loadPage(startLine - pageSize, null)"
          >
            <ChevronLeft class="h-3.5 w-3.5" /> 上一页
          </UiButton>
          <UiButton
            size="sm"
            :disabled="!filePath || !preview?.hasMore"
            @click="loadPage(startLine + pageSize, null)"
          >
            下一页 <ChevronRight class="h-3.5 w-3.5" />
          </UiButton>
          <UiButton size="sm" :disabled="!filePath" @click="loadTail">
            <ArrowDownToLine class="h-3.5 w-3.5" /> 末尾 Tail
          </UiButton>
        </div>

        <div class="flex items-center gap-1 rounded-lg bg-[var(--muted)] p-0.5">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs transition"
            :class="
              viewMode === 'raw'
                ? 'bg-[var(--card)] font-medium text-[var(--foreground)]'
                : 'text-[var(--muted-foreground)]'
            "
            @click="viewMode = 'raw'"
          >
            <Terminal class="h-3 w-3" /> 原文
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs transition"
            :class="
              viewMode === 'table'
                ? 'bg-[var(--card)] font-medium text-[var(--foreground)]'
                : 'text-[var(--muted-foreground)]'
            "
            @click="viewMode = 'table'"
          >
            <Table2 class="h-3 w-3" /> 表格
          </button>
        </div>
      </div>

      <div v-if="preview" class="mt-3 max-h-80 overflow-auto rounded-lg bg-[var(--muted)] p-2">
        <div v-if="viewMode === 'raw'" class="font-mono text-xs leading-relaxed">
          <div
            v-for="(line, idx) in preview.lines"
            :key="preview.startLine + idx"
            class="flex gap-3 rounded px-1.5 py-0.5"
            :class="
              activeHighlight === preview.startLine + idx
                ? 'bg-[var(--destructive)]/15 text-[var(--destructive)]'
                : ''
            "
          >
            <span
              class="w-14 shrink-0 select-none text-right tabular text-[var(--muted-foreground)]"
            >
              {{ preview.startLine + idx }}
            </span>
            <span class="whitespace-pre">{{ line }}</span>
          </div>
        </div>
        <table v-else class="w-full border-collapse text-left font-mono text-xs">
          <thead class="sticky top-0 bg-[var(--muted)]">
            <tr class="border-b border-[var(--border)] text-[11px] text-[var(--muted-foreground)]">
              <th class="w-12 py-1.5 pr-3 text-right font-medium">#</th>
              <th
                v-for="colIdx in maxTableCols"
                :key="colIdx"
                class="whitespace-nowrap px-2 py-1.5 font-medium"
              >
                列 {{ colIdx - 1 }}
              </th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="row in tableRows"
              :key="row.lineNumber"
              class="border-b border-[var(--border)]/50"
              :class="activeHighlight === row.lineNumber ? 'bg-[var(--destructive)]/15' : ''"
            >
              <td class="w-12 py-1 pr-3 text-right tabular text-[var(--muted-foreground)]">
                {{ row.lineNumber }}
              </td>
              <td v-for="(cell, cIdx) in row.cells" :key="cIdx" class="whitespace-nowrap px-2 py-1">
                {{ cell }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="mb-3 flex flex-wrap items-end gap-2">
        <label class="flex min-w-48 flex-1 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>流式检索关键词</span>
          <input
            v-model="searchQuery"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="输入订单号 / 卡号 / 关键字"
            @keyup.enter="runSearch(false)"
          />
        </label>
        <label class="flex w-28 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>限定列（0 起）</span>
          <input
            v-model="searchCol"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="全行"
          />
        </label>
        <label class="inline-flex h-8 cursor-pointer items-center gap-1.5 text-xs">
          <input v-model="caseSensitive" type="checkbox" class="accent-[var(--primary)]" />
          <span>区分大小写</span>
        </label>
        <UiButton
          variant="primary"
          size="sm"
          :disabled="busy || !filePath || !searchQuery.trim()"
          @click="runSearch(false)"
        >
          <Search class="h-3.5 w-3.5" /> 检索
        </UiButton>
        <UiButton
          size="sm"
          :disabled="busy || !filePath || !searchQuery.trim()"
          @click="runSearch(true)"
        >
          <Download class="h-3.5 w-3.5" /> 检索并导出
        </UiButton>
      </div>

      <div v-if="searchReport" class="flex flex-col gap-2">
        <div class="flex flex-wrap items-center gap-2 text-xs">
          <UiBadge tone="primary">
            命中 {{ searchReport.totalMatches.toLocaleString() }} 行
          </UiBadge>
          <span class="font-mono text-[11px] tabular text-[var(--muted-foreground)]">
            已扫 {{ searchReport.scannedLines.toLocaleString() }} 行 ·
            {{ formatDuration(searchReport.elapsedMs) }}
          </span>
        </div>
        <div v-if="searchReport.matches.length > 0" class="max-h-52 overflow-auto">
          <div
            v-for="m in searchReport.matches"
            :key="m.lineNumber"
            class="flex items-center gap-3 border-b border-[var(--border)]/50 py-1 text-xs"
          >
            <button
              type="button"
              class="inline-flex shrink-0 items-center gap-1 font-mono tabular text-[var(--primary)] hover:underline"
              @click="loadPage(Math.max(1, m.lineNumber - 5), m.lineNumber)"
            >
              #{{ m.lineNumber }} <ExternalLink class="h-3 w-3" />
            </button>
            <span class="truncate font-mono text-[var(--foreground)]">{{ m.preview }}</span>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
