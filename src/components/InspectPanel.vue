<script setup lang="ts">
import { ref, watch } from 'vue'
import {
  Check,
  CheckCircle2,
  Copy,
  Download,
  ExternalLink,
  Play,
  ShieldCheck,
} from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { buildInspectMarkdownReport, formatBytes, formatDuration } from '@/lib/format'
import { createTaskId, inspectFile, pickSavePath, validateRules, writeTextFile } from '@/lib/ipc'
import type {
  FileInspectReport,
  FileSniffResult,
  RulesValidateReport,
  TaskProgress,
} from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  sniff: FileSniffResult | null
  busy: boolean
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string]
  taskProgress: [progress: TaskProgress]
  taskEnd: []
  jumpToLine: [lineNumber: number]
  notify: [kind: 'info' | 'error', message: string]
}>()

const delimiter = ref(',')
const csvQuoted = ref(true)
const fixedWidth = ref('')
const skipHeader = ref(0)
const skipFooter = ref(0)
const report = ref<FileInspectReport | null>(null)
const copiedSha = ref(false)

// Phase 2：精确十进制金额与笔数汇总核对
const amountCol = ref('')
const expectedCount = ref('')
const expectedSum = ref('')
const rulesReport = ref<RulesValidateReport | null>(null)

const ISSUE_LABELS: Record<string, string> = {
  COLUMN_COUNT_MISMATCH: '列数不匹配',
  FIXED_WIDTH_MISMATCH: '定长不匹配',
  INVALID_UTF8: '非法 UTF-8',
}

function issueLabel(kind: string): string {
  return ISSUE_LABELS[kind] ?? kind
}

watch(
  () => props.sniff,
  (next) => {
    report.value = null
    rulesReport.value = null
    if (!next) return
    if (next.suggestedDelimiter) {
      delimiter.value = next.suggestedDelimiter
      fixedWidth.value = ''
    } else if (next.suggestedFixedByteWidth) {
      delimiter.value = ''
      fixedWidth.value = String(next.suggestedFixedByteWidth)
    }
    // 小文件（<= 20 MB）选中后自动执行预检，大文件交由用户手动确认后再扫描
    if (!next.isChkFile && next.byteSize <= 20 * 1024 * 1024) {
      void runInspect()
    }
  },
)

async function runInspect() {
  if (!props.filePath || props.busy) return
  const taskId = createTaskId('inspect')
  emit('taskStart', taskId, '正在流式预检大文件…')
  try {
    const fw = fixedWidth.value.trim() ? Number(fixedWidth.value.trim()) : null
    report.value = await inspectFile(
      taskId,
      props.filePath,
      {
        delimiter: delimiter.value ? delimiter.value[0] : null,
        csvQuoted: csvQuoted.value,
        fixedByteWidth: fw && fw > 0 ? fw : null,
        maxIssues: 50,
        skipHeaderLines: Math.max(0, Number(skipHeader.value) || 0),
        skipFooterLines: Math.max(0, Number(skipFooter.value) || 0),
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      report.value.healthy
        ? `预检通过：共 ${report.value.lineCount.toLocaleString()} 行，耗时 ${formatDuration(report.value.elapsedMs)}`
        : `预检完成：发现 ${report.value.invalidUtf8Lines + report.value.formatMismatchLines} 处异常`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runRulesValidate() {
  if (!props.filePath || props.busy) return
  const taskId = createTaskId('rules')
  emit('taskStart', taskId, '正在执行金额与笔数汇总核对…')
  try {
    const col = amountCol.value.trim() ? Number(amountCol.value.trim()) : null
    const cnt = expectedCount.value.trim() ? Number(expectedCount.value.trim()) : null
    rulesReport.value = await validateRules(
      taskId,
      props.filePath,
      {
        delimiter: delimiter.value ? delimiter.value[0] : ',',
        csvQuoted: csvQuoted.value,
        hasHeader: true,
        amountColumn: col !== null && col >= 0 ? col : null,
        expectedRecordCount: cnt !== null && cnt >= 0 ? cnt : null,
        expectedAmountSum: expectedSum.value.trim() || null,
        columnRules: [],
        maxIssues: 50,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      rulesReport.value.passed ? '汇总与规则核对通过' : '汇总或规则核对存在差异',
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function copySha256() {
  if (!report.value) return
  try {
    await navigator.clipboard.writeText(report.value.sha256)
    copiedSha.value = true
    window.setTimeout(() => {
      copiedSha.value = false
    }, 1500)
  } catch {
    emit('notify', 'error', '复制到剪贴板失败')
  }
}

async function exportReport(kind: 'json' | 'md') {
  if (!report.value) return
  const ext = kind === 'json' ? 'json' : 'md'
  const target = await pickSavePath(`${report.value.fileName}.inspect.${ext}`)
  if (!target) return
  try {
    const content =
      kind === 'json'
        ? JSON.stringify(report.value, null, 2)
        : buildInspectMarkdownReport(report.value)
    await writeTextFile(target, content)
    emit('notify', 'info', `预检报告已导出至：${target}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="flex flex-wrap items-end gap-3">
        <label class="flex w-24 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>分隔符</span>
          <input
            v-model="delimiter"
            maxlength="1"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder=","
          />
        </label>
        <label class="flex w-32 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>定长字节宽</span>
          <input
            v-model="fixedWidth"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="留空不检"
          />
        </label>
        <label class="flex w-24 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>跳过表头</span>
          <input
            v-model.number="skipHeader"
            type="number"
            min="0"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          />
        </label>
        <label class="flex w-24 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>跳过表尾</span>
          <input
            v-model.number="skipFooter"
            type="number"
            min="0"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          />
        </label>
        <label
          class="inline-flex h-8 cursor-pointer items-center gap-1.5 text-xs text-[var(--foreground)]"
        >
          <input v-model="csvQuoted" type="checkbox" class="accent-[var(--primary)]" />
          <span>RFC 4180 引号感知</span>
        </label>
        <div class="ml-auto flex flex-wrap gap-2">
          <UiButton
            variant="primary"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runInspect"
          >
            <Play class="h-3.5 w-3.5" /> 开始预检
          </UiButton>
          <UiButton v-if="report" size="sm" @click="exportReport('md')">
            <Download class="h-3.5 w-3.5" /> 导出 MD
          </UiButton>
          <UiButton v-if="report" size="sm" @click="exportReport('json')">
            <Download class="h-3.5 w-3.5" /> 导出 JSON
          </UiButton>
        </div>
      </div>
    </section>

    <section v-if="report" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <div class="rounded-lg bg-[var(--muted)] p-3">
          <div class="text-[11px] text-[var(--muted-foreground)]">文件大小</div>
          <div class="mt-1 font-mono text-base font-semibold tabular">
            {{ formatBytes(report.byteSize) }}
          </div>
          <div class="font-mono text-[11px] tabular text-[var(--muted-foreground)]">
            {{ report.byteSize.toLocaleString() }} B
          </div>
        </div>
        <div class="rounded-lg bg-[var(--muted)] p-3">
          <div class="text-[11px] text-[var(--muted-foreground)]">总行数 / 空行</div>
          <div class="mt-1 font-mono text-base font-semibold tabular">
            {{ report.lineCount.toLocaleString() }}
          </div>
          <div class="font-mono text-[11px] tabular text-[var(--muted-foreground)]">
            空行 {{ report.blankLines.toLocaleString() }} · {{ report.throughputMbS }} MB/s
          </div>
        </div>
        <div class="rounded-lg bg-[var(--muted)] p-3">
          <div class="text-[11px] text-[var(--muted-foreground)]">非法 UTF-8 行</div>
          <div
            class="mt-1 font-mono text-base font-semibold tabular"
            :class="{ 'text-[var(--destructive)]': report.invalidUtf8Lines > 0 }"
          >
            {{ report.invalidUtf8Lines.toLocaleString() }}
          </div>
        </div>
        <div class="rounded-lg bg-[var(--muted)] p-3">
          <div class="text-[11px] text-[var(--muted-foreground)]">格式不匹配行</div>
          <div
            class="mt-1 font-mono text-base font-semibold tabular"
            :class="{ 'text-[var(--destructive)]': report.formatMismatchLines > 0 }"
          >
            {{ report.formatMismatchLines.toLocaleString() }}
          </div>
        </div>
      </div>

      <div class="mt-3 flex flex-wrap items-center gap-2">
        <UiBadge :tone="report.healthy ? 'success' : 'destructive'">
          {{ report.healthy ? '预检健康' : '发现异常' }}
        </UiBadge>
        <UiBadge :tone="report.hasUtf8Bom ? 'warning' : 'neutral'">
          {{ report.hasUtf8Bom ? '含 UTF-8 BOM' : '无 BOM' }}
        </UiBadge>
        <UiBadge :tone="report.lineEnding === 'MIXED' ? 'warning' : 'neutral'">
          换行：{{ report.lineEnding }}
        </UiBadge>
        <UiBadge v-if="report.expectedColumns" tone="primary">
          基准列数：{{ report.expectedColumns }}
        </UiBadge>
        <UiBadge tone="neutral"> 耗时 {{ formatDuration(report.elapsedMs) }} </UiBadge>
      </div>

      <div
        class="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg bg-[var(--muted)] px-3 py-2"
      >
        <span class="break-all font-mono text-xs text-[var(--muted-foreground)]">
          SHA-256: {{ report.sha256 }}
        </span>
        <UiButton size="sm" variant="ghost" @click="copySha256">
          <Check v-if="copiedSha" class="h-3.5 w-3.5 text-[var(--success)]" />
          <Copy v-else class="h-3.5 w-3.5" />
          <span>{{ copiedSha ? '已复制' : '复制' }}</span>
        </UiButton>
      </div>

      <div v-if="report.issues.length > 0" class="mt-3 overflow-x-auto">
        <table class="w-full border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border)] text-[var(--muted-foreground)]">
              <th class="whitespace-nowrap py-2 pr-4 font-medium">行号（点击跳转）</th>
              <th class="whitespace-nowrap py-2 pr-4 font-medium">类型</th>
              <th class="py-2 font-medium">详情</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="issue in report.issues"
              :key="`${issue.lineNumber}-${issue.kind}`"
              class="border-b border-[var(--border)]/60 hover:bg-[var(--muted)]/60"
            >
              <td class="py-1.5 pr-4">
                <button
                  type="button"
                  class="inline-flex items-center gap-1 font-mono tabular text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                  @click="emit('jumpToLine', issue.lineNumber)"
                >
                  {{ issue.lineNumber }}
                  <ExternalLink class="h-3 w-3" />
                </button>
              </td>
              <td class="py-1.5 pr-4">
                <UiBadge tone="destructive" :title="issue.kind">
                  {{ issueLabel(issue.kind) }}
                </UiBadge>
              </td>
              <td class="py-1.5">{{ issue.detail }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-else class="mt-3 inline-flex items-center gap-1.5 text-xs text-[var(--success)]">
        <CheckCircle2 class="h-4 w-4" /> 未发现 UTF-8 编码或列数/定长格式异常。
      </div>
    </section>

    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="mb-3 flex items-center justify-between gap-2">
        <div>
          <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
            尾标汇总核对（精确十进制金额 & 笔数）
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            采用整数缩放累加（零浮点误差），核对明细记录数与金额总和
          </p>
        </div>
        <UiButton
          size="sm"
          class="w-28 shrink-0 whitespace-nowrap"
          :disabled="busy || !filePath"
          @click="runRulesValidate"
        >
          <ShieldCheck class="h-3.5 w-3.5" /> 执行核对
        </UiButton>
      </div>
      <div class="flex flex-wrap gap-3">
        <label class="flex w-36 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>金额列序号（0 起）</span>
          <input
            v-model="amountCol"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="例如 3"
          />
        </label>
        <label class="flex w-40 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>期望明细笔数（可选）</span>
          <input
            v-model="expectedCount"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="例如 100000"
          />
        </label>
        <label class="flex w-44 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>期望金额总和（可选）</span>
          <input
            v-model="expectedSum"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="例如 12345.67"
          />
        </label>
      </div>
      <div v-if="rulesReport" class="mt-3 flex flex-wrap items-center gap-2 text-xs">
        <UiBadge :tone="rulesReport.passed ? 'success' : 'destructive'">
          {{ rulesReport.passed ? '汇总核对通过' : '汇总核对不通过' }}
        </UiBadge>
        <span class="font-mono tabular text-[var(--muted-foreground)]">
          明细笔数：{{ rulesReport.dataRecords.toLocaleString() }}
        </span>
        <span v-if="rulesReport.amountSum" class="font-mono tabular text-[var(--foreground)]">
          精确累加和：{{ rulesReport.amountSum }}
        </span>
      </div>
    </section>
  </div>
</template>
