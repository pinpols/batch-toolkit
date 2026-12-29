<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  Check,
  CheckCircle2,
  Copy,
  Download,
  ExternalLink,
  FileArchive,
  FileJson2,
  Play,
  ShieldCheck,
} from 'lucide-vue-next'

import InspectExtraTabs from '@/components/InspectExtraTabs.vue'
import InspectFormatCards from '@/components/InspectFormatCards.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import UiTabs from '@/components/ui/UiTabs.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { buildInspectMarkdownReport, formatBytes, formatDuration } from '@/lib/format'
import {
  createTaskId,
  inspectFile,
  inspectGzip,
  inspectJsonl,
  pickSavePath,
  validateRules,
  writeTextFile,
} from '@/lib/ipc'
import type {
  FileInspectReport,
  FileSniffResult,
  GzipInspectReport,
  JsonlInspectReport,
  RulesValidateReport,
  TaskOutcome,
  TaskProgress,
} from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  fileVersion?: number
  sniff: FileSniffResult | null
  busy: boolean
  droppedDir?: string
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string, inputPath?: string | null]
  taskProgress: [taskId: string, progress: TaskProgress]
  taskEnd: [taskId: string, outcome?: TaskOutcome]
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

const activeSubTab = ref<'basic' | 'schema' | 'profile' | 'directory'>('basic')
watch(
  () => props.droppedDir,
  (dir) => dir && (activeSubTab.value = 'directory'),
  { immediate: true },
)
const gzipReport = ref<GzipInspectReport | null>(null)
const jsonlReport = ref<JsonlInspectReport | null>(null)
let fileEpoch = 0
let requestSeq = 0
let activeReportSeq = 0
const pendingAutoInspectPath = ref<string | null>(null)
let lastAutoInspectedSniff: FileSniffResult | null = null

const isGzipFile = computed(() => props.filePath.toLowerCase().endsWith('.gz'))
const isJsonlFile = computed(() => /\.(jsonl|ndjson)$/i.test(props.filePath))

async function runScopedTask<T>(
  prefix: string,
  label: string,
  runner: (taskId: string, targetPath: string, onProgress: (p: TaskProgress) => void) => Promise<T>,
  onSuccess: (res: T, isCurrent: boolean) => { kind: 'info' | 'error'; message: string },
) {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const taskId = createTaskId(prefix)
  const epoch = fileEpoch
  const seq = ++requestSeq
  const isCurrent = () => epoch === fileEpoch && seq === requestSeq && props.filePath === targetPath
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, label, targetPath)
  try {
    const res = await runner(taskId, targetPath, (p) => emit('taskProgress', taskId, p))
    const cur = isCurrent()
    const { kind, message } = onSuccess(res, cur)
    outcome =
      kind === 'error' ? { status: 'error', message } : { status: 'success', summary: message }
    if (cur) emit('notify', kind, message)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (isCurrent()) emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

function runGzipInspect() {
  if (!props.filePath || props.busy) return
  gzipReport.value = null
  const opts = { delimiter: delimiter.value?.[0] ?? ',', csvQuoted: csvQuoted.value, maxIssues: 50 }
  return runScopedTask(
    'gz-inspect',
    '正在零落盘流式直检 .gz 压缩文件…',
    (id, path, onP) => inspectGzip(id, path, opts, onP),
    (res, cur) => {
      if (cur) gzipReport.value = res
      const bad = res.invalidUtf8Lines + res.formatMismatchLines
      return {
        kind: res.healthy ? 'info' : 'error',
        message: res.healthy
          ? `.gz 直检通过：共 ${res.lineCount.toLocaleString()} 行`
          : `.gz 直检发现 ${bad} 处异常`,
      }
    },
  )
}

function runJsonlInspect() {
  if (!props.filePath || props.busy) return
  jsonlReport.value = null
  return runScopedTask(
    'jsonl-inspect',
    '正在流式校验 JSONL / NDJSON 文件…',
    (id, path, onP) => inspectJsonl(id, path, 50, onP),
    (res, cur) => {
      if (cur) jsonlReport.value = res
      return {
        kind: res.healthy ? 'info' : 'error',
        message: res.healthy
          ? `JSONL 校验通过：${res.validObjects.toLocaleString()} 条有效对象`
          : `JSONL 发现 ${res.invalidLines} 行非法 JSON`,
      }
    },
  )
}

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
const issueLabel = (kind: string) => ISSUE_LABELS[kind] ?? kind
const isAutoInspectCandidate = (next: FileSniffResult | null): next is FileSniffResult =>
  Boolean(next && !next.isChkFile && next.byteSize <= 20 * 1024 * 1024)

watch(
  () => [props.filePath, props.fileVersion ?? 0, props.sniff] as const,
  ([nextPath, , next]) => {
    fileEpoch += 1
    activeReportSeq = 0
    report.value = null
    rulesReport.value = null
    gzipReport.value = null
    jsonlReport.value = null
    pendingAutoInspectPath.value = null
    if (!nextPath || !next) return
    if (next.suggestedDelimiter) {
      delimiter.value = next.suggestedDelimiter
      fixedWidth.value = ''
    } else if (next.suggestedFixedByteWidth) {
      delimiter.value = ''
      fixedWidth.value = String(next.suggestedFixedByteWidth)
    }
    // 小文件（<= 20 MB）选中后自动执行预检；忙碌时暂存最新文件，空闲后补跑且不重复扫描
    if (isAutoInspectCandidate(next) && next !== lastAutoInspectedSniff) {
      if (props.busy) pendingAutoInspectPath.value = nextPath
      else void ((lastAutoInspectedSniff = next), runInspect())
    }
  },
  { immediate: true },
)

watch(
  () => props.busy,
  (isBusy) => {
    if (isBusy || !pendingAutoInspectPath.value) return
    const queuedPath = pendingAutoInspectPath.value
    pendingAutoInspectPath.value = null
    if (
      queuedPath === props.filePath &&
      isAutoInspectCandidate(props.sniff) &&
      props.sniff !== lastAutoInspectedSniff
    ) {
      lastAutoInspectedSniff = props.sniff
      void runInspect()
    }
  },
)

function runInspect() {
  if (!props.filePath || props.busy) return
  pendingAutoInspectPath.value = null
  if (props.sniff) lastAutoInspectedSniff = props.sniff
  activeReportSeq = 0
  report.value = null
  const fw = fixedWidth.value.trim() ? Number(fixedWidth.value.trim()) : null
  const opts = {
    delimiter: delimiter.value?.[0] ?? null,
    csvQuoted: csvQuoted.value,
    fixedByteWidth: fw && fw > 0 ? fw : null,
    maxIssues: 50,
    skipHeaderLines: Math.max(0, Number(skipHeader.value) || 0),
    skipFooterLines: Math.max(0, Number(skipFooter.value) || 0),
  }
  return runScopedTask(
    'inspect',
    '正在流式预检大文件…',
    (id, path, onP) => inspectFile(id, path, opts, onP),
    (res, cur) => {
      if (cur) {
        report.value = res
        activeReportSeq = requestSeq
      }
      const bad = res.invalidUtf8Lines + res.formatMismatchLines
      return {
        kind: 'info',
        message: res.healthy
          ? `预检通过：共 ${res.lineCount.toLocaleString()} 行，耗时 ${formatDuration(res.elapsedMs)}`
          : `预检完成：发现 ${bad} 处异常`,
      }
    },
  )
}

function runRulesValidate() {
  if (!props.filePath || props.busy) return
  rulesReport.value = null
  const col = amountCol.value.trim() ? Number(amountCol.value.trim()) : null
  const cnt = expectedCount.value.trim() ? Number(expectedCount.value.trim()) : null
  const opts = {
    delimiter: delimiter.value?.[0] ?? ',',
    csvQuoted: csvQuoted.value,
    hasHeader: true,
    amountColumn: col !== null && col >= 0 ? col : null,
    expectedRecordCount: cnt !== null && cnt >= 0 ? cnt : null,
    expectedAmountSum: expectedSum.value.trim() || null,
    columnRules: [],
    maxIssues: 50,
  }
  return runScopedTask(
    'rules',
    '正在执行金额与笔数汇总核对…',
    (id, path, onP) => validateRules(id, path, opts, onP),
    (res, cur) => {
      if (cur) rulesReport.value = res
      return { kind: 'info', message: res.passed ? '汇总与规则核对通过' : '汇总或规则核对存在差异' }
    },
  )
}

async function copySha256() {
  if (!report.value) return
  try {
    await navigator.clipboard.writeText(report.value.sha256)
    copiedSha.value = true
    window.setTimeout(() => (copiedSha.value = false), 1500)
  } catch {
    emit('notify', 'error', '复制到剪贴板失败')
  }
}

async function exportReport(kind: 'json' | 'md') {
  const snapshot = report.value
  if (!snapshot) return
  const snapshotEpoch = fileEpoch
  const snapshotSeq = activeReportSeq
  const target = await pickSavePath(`${snapshot.fileName}.inspect.${kind}`)
  if (!target || fileEpoch !== snapshotEpoch || activeReportSeq !== snapshotSeq) return
  try {
    const content =
      kind === 'json' ? JSON.stringify(snapshot, null, 2) : buildInspectMarkdownReport(snapshot)
    await writeTextFile(target, content)
    emit('notify', 'info', `预检报告已导出至：${target}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- 子视图切换胶囊（结构预检 / Schema 与尾标 / 列级画像 / 目录巡检） -->
    <div class="flex flex-wrap items-center justify-between gap-2">
      <UiTabs
        v-model="activeSubTab"
        :items="[
          { id: 'basic', label: '结构预检' },
          { id: 'schema', label: '契约尾标' },
          { id: 'profile', label: '列级画像' },
          { id: 'directory', label: '目录巡检' },
        ]"
      />

      <div v-if="activeSubTab === 'basic'" class="flex flex-wrap gap-2">
        <UiButton
          v-if="isGzipFile"
          size="sm"
          variant="primary"
          :disabled="busy"
          @click="runGzipInspect"
        >
          <FileArchive class="h-3.5 w-3.5" /> 检查 .gz 压缩包
        </UiButton>
        <UiButton
          v-if="isJsonlFile"
          size="sm"
          variant="primary"
          :disabled="busy"
          @click="runJsonlInspect"
        >
          <FileJson2 class="h-3.5 w-3.5" /> 检查 JSONL 格式
        </UiButton>
      </div>
    </div>

    <InspectExtraTabs
      v-if="activeSubTab !== 'basic'"
      :tab="activeSubTab"
      :file-path="filePath"
      :file-version="fileVersion"
      :delimiter="delimiter || ','"
      :busy="busy"
      :dropped-dir="droppedDir"
      @task-start="(id, label, inputPath) => emit('taskStart', id, label, inputPath)"
      @task-progress="(id, p) => emit('taskProgress', id, p)"
      @task-end="(id, o) => emit('taskEnd', id, o)"
      @notify="(k, m) => emit('notify', k, m)"
    />

    <template v-else>
      <InspectFormatCards :gzip-report="gzipReport" :jsonl-report="jsonlReport" />

      <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div
          class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
        >
          <div>
            <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              文件格式体检
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              快速检查大文件的编码、列数、定长、换行符和文件指纹，大文件也不卡顿
            </p>
          </div>
          <div class="flex flex-wrap gap-2">
            <UiButton
              variant="primary"
              size="sm"
              class="w-24 shrink-0 whitespace-nowrap"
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

        <div class="grid grid-cols-2 gap-3 @2xl:grid-cols-5">
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>分隔符</span>
            <input v-model="delimiter" maxlength="1" class="ot-input w-full" placeholder="," />
          </label>
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>定长字节宽</span>
            <input v-model="fixedWidth" class="ot-input w-full" placeholder="留空不检" />
          </label>
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>跳过表头</span>
            <input
              v-model.number="skipHeader"
              type="number"
              min="0"
              class="ot-input w-full tabular"
            />
          </label>
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>跳过表尾</span>
            <input
              v-model.number="skipFooter"
              type="number"
              min="0"
              class="ot-input w-full tabular"
            />
          </label>
          <div class="flex items-end">
            <label
              class="inline-flex h-8 cursor-pointer items-center gap-1.5 text-xs text-[var(--foreground)]"
            >
              <input v-model="csvQuoted" type="checkbox" class="accent-[var(--primary)]" />
              <span>识别带引号字段</span>
            </label>
          </div>
        </div>
      </section>

      <section v-if="report" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div class="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
          <div class="ot-tile">
            <div class="text-[11px] text-[var(--muted-foreground)]">文件大小</div>
            <div class="mt-1 font-mono text-base font-semibold tabular">
              {{ formatBytes(report.byteSize) }}
            </div>
            <div class="font-mono text-[11px] tabular text-[var(--muted-foreground)]">
              {{ report.byteSize.toLocaleString() }} B
            </div>
          </div>
          <div class="ot-tile">
            <div class="text-[11px] text-[var(--muted-foreground)]">总行数 / 空行</div>
            <div class="mt-1 font-mono text-base font-semibold tabular">
              {{ report.lineCount.toLocaleString() }}
            </div>
            <div class="font-mono text-[11px] tabular text-[var(--muted-foreground)]">
              空行 {{ report.blankLines.toLocaleString() }} · {{ report.throughputMbS }} MB/s
            </div>
          </div>
          <div class="ot-tile">
            <div class="text-[11px] text-[var(--muted-foreground)]">非法 UTF-8 行</div>
            <div
              class="mt-1 font-mono text-base font-semibold tabular"
              :class="{ 'text-[var(--destructive)]': report.invalidUtf8Lines > 0 }"
            >
              {{ report.invalidUtf8Lines.toLocaleString() }}
            </div>
          </div>
          <div class="ot-tile">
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
        <div
          class="mb-3.5 flex items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
        >
          <div>
            <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              金额与笔数汇总核对
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              精确累加每一笔金额，核对明细总条数与总金额（无小数误差）
            </p>
          </div>
          <UiButton
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runRulesValidate"
          >
            <ShieldCheck class="h-3.5 w-3.5" /> 开始核对
          </UiButton>
        </div>
        <div class="grid grid-cols-1 gap-3 @2xl:grid-cols-3">
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>金额列位置（从 0 开始）</span>
            <input v-model="amountCol" class="ot-input w-full" placeholder="例如 3" />
          </label>
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>预期总笔数（选填）</span>
            <input v-model="expectedCount" class="ot-input w-full" placeholder="例如 100000" />
          </label>
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>预期总金额（选填）</span>
            <input v-model="expectedSum" class="ot-input w-full" placeholder="例如 12345.67" />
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
    </template>
  </div>
</template>
