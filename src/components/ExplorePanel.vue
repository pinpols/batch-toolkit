<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  ArrowDownToLine,
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  Ruler,
  Search,
  Table2,
  Terminal,
} from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { formatDuration, parseDelimitedRow } from '@/lib/format'
import { createTaskId, pickSavePath, previewLines, previewTail, searchFile } from '@/lib/ipc'
import type { FilePreview, FileSearchReport, TaskOutcome, TaskProgress } from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  fileVersion?: number
  delimiter: string
  highlightLine: number | null
  highlightSeq?: number
  busy: boolean
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string, inputPath?: string | null]
  taskProgress: [taskId: string, progress: TaskProgress]
  taskEnd: [taskId: string, outcome?: TaskOutcome]
  notify: [kind: 'info' | 'error', message: string]
}>()

const startLine = ref(1)
const pageSize = ref(50)
const viewMode = ref<'raw' | 'table' | 'ruler'>('raw')
const tableFirstRowHeader = ref(true)
const rulerWidthsRaw = ref('12,10,10,16')
const preview = ref<FilePreview | null>(null)
const activeHighlight = ref<number | null>(null)

const rulerWidths = computed(() =>
  rulerWidthsRaw.value
    .split(',')
    .map((s) => Number(s.trim()))
    .filter((n) => Number.isFinite(n) && n > 0),
)

const rulerScaleHeader = computed(() => {
  const total = Math.max(
    48,
    rulerWidths.value.reduce((a, b) => a + b, 0),
  )
  let bar = ''
  for (let i = 0; i < total; i += 10) {
    const label = String(i)
    bar += label + '.'.repeat(Math.max(0, 10 - label.length))
  }
  return bar.slice(0, total)
})

function sliceFixedLine(line: string, widths: number[]): string[] {
  if (widths.length === 0) return [line]
  const out: string[] = []
  let offset = 0
  for (const w of widths) {
    out.push(line.slice(offset, offset + w))
    offset += w
  }
  if (offset < line.length) {
    out.push(line.slice(offset))
  }
  return out
}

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

// 当首行作为表头展示且位于第 1 页时，从数据体中剔除第 1 行，保留真实物理行号（2, 3, ...）
const tableBodyRows = computed(() => {
  if (tableFirstRowHeader.value && preview.value?.startLine === 1) {
    return tableRows.value.slice(1)
  }
  return tableRows.value
})

// 防止快速切换或清空文件时，较慢的旧异步预览/搜索响应反向覆盖最新状态
let previewRequestSeq = 0
let searchRequestSeq = 0

async function loadPage(targetStart: number, highlight: number | null = null) {
  const filePath = props.filePath
  if (!filePath) return
  const seq = ++previewRequestSeq
  try {
    const safeStart = Math.max(1, targetStart)
    startLine.value = safeStart
    activeHighlight.value = highlight
    const result = await previewLines(filePath, safeStart, pageSize.value)
    if (seq !== previewRequestSeq || props.filePath !== filePath) return
    preview.value = result
  } catch (e) {
    if (seq !== previewRequestSeq || props.filePath !== filePath) return
    emit('notify', 'error', String(e))
  }
}

async function loadTail() {
  const filePath = props.filePath
  if (!filePath) return
  const seq = ++previewRequestSeq
  try {
    activeHighlight.value = null
    const result = await previewTail(filePath, pageSize.value)
    if (seq !== previewRequestSeq || props.filePath !== filePath) return
    preview.value = result
    startLine.value = result.startLine
  } catch (e) {
    if (seq !== previewRequestSeq || props.filePath !== filePath) return
    emit('notify', 'error', String(e))
  }
}

async function runSearch(withExport = false) {
  const targetPath = props.filePath
  if (!targetPath || !searchQuery.value.trim() || props.busy) return
  const seq = ++searchRequestSeq
  let exportPath: string | null = null
  if (withExport) {
    exportPath = await pickSavePath('search-matches.txt')
    if (!exportPath || props.busy || seq !== searchRequestSeq || props.filePath !== targetPath) {
      return
    }
  }
  searchReport.value = null
  const taskId = createTaskId('search')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式检索大文件…', targetPath)
  try {
    const col = searchCol.value.trim() ? Number(searchCol.value.trim()) : null
    const result = await searchFile(
      taskId,
      targetPath,
      {
        query: searchQuery.value,
        caseSensitive: caseSensitive.value,
        columnIndex: col !== null && col >= 0 ? col : null,
        delimiter: props.delimiter || ',',
        csvQuoted: true,
        maxMatches: 100,
        exportPath,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const summary = `检索完成：命中 ${result.totalMatches.toLocaleString()} 行（耗时 ${formatDuration(result.elapsedMs)}）`
    outcome = { status: 'success', summary, outputPath: result.exportedPath }
    if (seq !== searchRequestSeq || props.filePath !== targetPath) return
    searchReport.value = result
    emit('notify', 'info', summary)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (seq !== searchRequestSeq || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  ([next], prev) => {
    previewRequestSeq += 1
    searchRequestSeq += 1
    preview.value = null
    searchReport.value = null
    activeHighlight.value = null
    startLine.value = 1
    if (next) {
      if (prev === undefined && props.highlightLine) {
        void loadPage(Math.max(1, props.highlightLine - 5), props.highlightLine)
      } else {
        void loadPage(1, null)
      }
    }
  },
  { immediate: true },
)

watch(
  () => [props.highlightLine, props.highlightSeq ?? 0] as const,
  ([line]) => {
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
              class="ot-input h-7 w-24 tabular"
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
            <ArrowDownToLine class="h-3.5 w-3.5" /> 跳到末尾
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
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs transition"
            :class="
              viewMode === 'ruler'
                ? 'bg-[var(--card)] font-medium text-[var(--foreground)]'
                : 'text-[var(--muted-foreground)]'
            "
            @click="viewMode = 'ruler'"
          >
            <Ruler class="h-3 w-3" /> 标尺
          </button>
        </div>
      </div>

      <div v-if="viewMode === 'table'" class="mt-2.5 flex items-center gap-3 text-xs">
        <label
          class="inline-flex h-7 cursor-pointer items-center gap-1.5 text-[var(--muted-foreground)]"
        >
          <input v-model="tableFirstRowHeader" type="checkbox" class="accent-[var(--primary)]" />
          <span>首行作为表头展示（当前页第 1 行）</span>
        </label>
      </div>
      <div v-if="viewMode === 'ruler'" class="mt-2.5 flex items-center gap-2 text-xs">
        <span class="text-[var(--muted-foreground)]">每列宽度（用逗号隔开）</span>
        <input v-model="rulerWidthsRaw" class="ot-input w-48" placeholder="例如 12,10,10,16" />
      </div>

      <div
        v-if="preview"
        class="mt-3 max-h-80 overflow-auto rounded-lg border border-[var(--border)]/70 bg-[var(--canvas)]/70 p-2"
      >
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
        <div v-else-if="viewMode === 'ruler'" class="font-mono text-xs leading-relaxed">
          <div
            class="sticky top-0 flex gap-3 border-b border-[var(--border)] bg-[var(--muted)] px-1.5 py-1 text-[11px] text-[var(--muted-foreground)]"
          >
            <span class="w-14 shrink-0 text-right">标尺</span>
            <span class="whitespace-pre">{{ rulerScaleHeader }}</span>
          </div>
          <div
            v-for="(line, idx) in preview.lines"
            :key="preview.startLine + idx"
            class="flex gap-3 rounded px-1.5 py-0.5"
            :class="activeHighlight === preview.startLine + idx ? 'bg-[var(--destructive)]/15' : ''"
          >
            <span
              class="w-14 shrink-0 select-none text-right tabular text-[var(--muted-foreground)]"
            >
              {{ preview.startLine + idx }}
            </span>
            <span class="whitespace-pre">
              <span
                v-for="(seg, sIdx) in sliceFixedLine(line, rulerWidths)"
                :key="sIdx"
                class="border-r border-[var(--primary)]/35 px-0.5"
                :class="sIdx % 2 === 0 ? 'bg-[var(--primary)]/8' : ''"
                >{{ seg }}</span
              >
            </span>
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
                <template
                  v-if="
                    tableFirstRowHeader &&
                    preview.startLine === 1 &&
                    tableRows[0]?.cells[colIdx - 1]
                  "
                >
                  {{ tableRows[0].cells[colIdx - 1] }}
                  <span class="ml-1 text-[11px] opacity-60">#{{ colIdx }}</span>
                </template>
                <template v-else>列 {{ colIdx }}</template>
              </th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="row in tableBodyRows"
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
      <div
        class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
      >
        <div>
          <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
            全文内容搜索
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            按关键字在整行或指定列中快速查找，并可将匹配行另存导出
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <UiButton
            variant="primary"
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath || !searchQuery.trim()"
            @click="runSearch(false)"
          >
            <Search class="h-3.5 w-3.5" /> 搜索
          </UiButton>
          <UiButton
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath || !searchQuery.trim()"
            @click="runSearch(true)"
          >
            <Download class="h-3.5 w-3.5" /> 搜索导出
          </UiButton>
        </div>
      </div>

      <div class="mb-3 flex flex-wrap items-end gap-3">
        <label class="flex min-w-48 flex-1 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>搜索关键词</span>
          <input
            v-model="searchQuery"
            class="ot-input w-full"
            placeholder="输入订单号 / 卡号 / 关键字"
            @keyup.enter="runSearch(false)"
          />
        </label>
        <label class="flex w-32 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>仅查指定列（从 0 起）</span>
          <input v-model="searchCol" class="ot-input w-full" placeholder="默认整行" />
        </label>
        <label class="inline-flex h-8 cursor-pointer items-center gap-1.5 text-xs">
          <input v-model="caseSensitive" type="checkbox" class="accent-[var(--primary)]" />
          <span>区分大小写</span>
        </label>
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
