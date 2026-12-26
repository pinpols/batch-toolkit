<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  Activity,
  Clock,
  Copy,
  Download,
  Filter,
  Play,
  Scissors,
  ScrollText,
} from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, pickSavePath, revealInFolder, writeTextFile } from '@/lib/ipc'
import { analyzeLogFile, extractLogTrace, sliceLogByTime } from '@/lib/ipcOps'
import { formatLogAnalyzeReportMarkdown } from '@/lib/reportExport'
import type {
  LogAnalyzeReport,
  LogLevel,
  LogMinuteBucket,
  LogTimeSliceReport,
  LogTraceExtractReport,
} from '@/types/ops'
import type { TaskProgress } from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  busy: boolean
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string]
  taskProgress: [progress: TaskProgress]
  taskEnd: []
  jumpToLine: [lineNumber: number]
  notify: [kind: 'info' | 'error', message: string]
}>()

const activeTab = ref<'analyze' | 'slice' | 'trace'>('analyze')

// 1. 诊断
const topN = ref(20)
const report = ref<LogAnalyzeReport | null>(null)
const expandedFp = ref<string | null>(null)

// 2. 时间窗二分切片
const sliceStart = ref('')
const sliceEnd = ref('')
const sliceLinear = ref(false)
const sliceReport = ref<LogTimeSliceReport | null>(null)

// 3. 链路抽丝
const traceKeywords = ref('')
const traceIgnoreCase = ref(false)
const traceLevels = ref<LogLevel[]>([])
const traceMaxEvents = ref(0)
const traceReport = ref<LogTraceExtractReport | null>(null)

watch(
  () => props.filePath,
  () => {
    report.value = null
    expandedFp.value = null
    sliceStart.value = ''
    sliceEnd.value = ''
    sliceReport.value = null
    traceReport.value = null
  },
)

const maxMinuteErrors = computed(() => {
  if (!report.value || report.value.minuteBuckets.length === 0) return 1
  return Math.max(1, ...report.value.minuteBuckets.map((b) => b.errorCount))
})

const errorBuckets = computed(() => {
  if (!report.value) return []
  const withErrors = report.value.minuteBuckets.filter((b) => b.errorCount > 0)
  return withErrors.length > 0 ? withErrors.slice(0, 60) : report.value.minuteBuckets.slice(0, 60)
})

function toggleLevel(lv: LogLevel) {
  const idx = traceLevels.value.indexOf(lv)
  if (idx >= 0) {
    traceLevels.value.splice(idx, 1)
  } else {
    traceLevels.value.push(lv)
  }
}

function prefillSliceFromBucket(b: LogMinuteBucket) {
  sliceStart.value = `${b.minute}:00`
  sliceEnd.value = `${b.minute}:59`
  activeTab.value = 'slice'
  emit('notify', 'info', `已预填时间窗 ${b.minute}:00 ~ ${b.minute}:59`)
}

async function copySnippet(text: string) {
  try {
    await navigator.clipboard.writeText(text)
    emit('notify', 'info', '已复制异常堆栈样例')
  } catch {
    emit('notify', 'error', '复制失败')
  }
}

async function exportLogReportMd() {
  if (!report.value) return
  const out = await pickSavePath(`${deriveSiblingPath(report.value.path, 'log_report')}.md`)
  if (!out) return
  try {
    await writeTextFile(out, formatLogAnalyzeReportMarkdown(report.value))
    emit('notify', 'info', `已导出大日志诊断报告：${out}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function runAnalyze() {
  if (!props.filePath || props.busy) return
  const taskId = createTaskId('log_analyze')
  emit('taskStart', taskId, '正在流式扫描大日志与聚合异常栈…')
  try {
    report.value = await analyzeLogFile(
      taskId,
      props.filePath,
      { topN: topN.value, maxBuckets: 1440 },
      (p) => emit('taskProgress', p),
    )
    if (report.value.firstTimestamp && !sliceStart.value) {
      sliceStart.value = report.value.firstTimestamp
    }
    if (report.value.lastTimestamp && !sliceEnd.value) {
      sliceEnd.value = report.value.lastTimestamp
    }
    emit(
      'notify',
      'info',
      `日志诊断完成：${report.value.totalEvents} 条事件，ERROR ${report.value.errorEvents}，异常指纹 ${report.value.topErrors.length} 类`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runSlice() {
  if (!props.filePath || props.busy) return
  if (!sliceStart.value.trim() || !sliceEnd.value.trim()) {
    emit('notify', 'error', '请填写起始与结束时间（例如 2026-12-26 02:10:00）')
    return
  }
  const out = await pickSavePath(deriveSiblingPath(props.filePath, 'slice'))
  if (!out) return
  const taskId = createTaskId('log_slice')
  emit('taskStart', taskId, '正在定位时间窗并流式导出日志切片…')
  try {
    sliceReport.value = await sliceLogByTime(
      taskId,
      props.filePath,
      out,
      {
        startTime: sliceStart.value.trim(),
        endTime: sliceEnd.value.trim(),
        forceLinear: sliceLinear.value,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `切片完成（${sliceReport.value.usedBinarySearch ? '二分查找命中' : '顺序扫描'}）：导出 ${sliceReport.value.matchedLines} 行（${formatBytes(sliceReport.value.outputBytes)}），耗时 ${sliceReport.value.elapsedMs}ms`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runTraceExtract() {
  if (!props.filePath || props.busy) return
  const keywords = traceKeywords.value
    .split(/[,，\n]/)
    .map((s) => s.trim())
    .filter(Boolean)
  if (keywords.length === 0 && traceLevels.value.length === 0) {
    emit('notify', 'error', '请输入至少一个 traceId / 关键词，或勾选目标日志级别')
    return
  }
  const out = await pickSavePath(deriveSiblingPath(props.filePath, 'trace'))
  if (!out) return
  const taskId = createTaskId('log_trace')
  emit('taskStart', taskId, '正在按多行事件流式抽丝链路日志…')
  try {
    traceReport.value = await extractLogTrace(
      taskId,
      props.filePath,
      out,
      {
        keywords,
        ignoreCase: traceIgnoreCase.value,
        levels: traceLevels.value,
        maxEvents: Math.max(0, traceMaxEvents.value),
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `抽丝完成：命中 ${traceReport.value.matchedEvents} 条多行事件（${traceReport.value.writtenLines} 行），耗时 ${traceReport.value.elapsedMs}ms`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- 模块顶栏切换 -->
    <div class="ot-card flex flex-wrap items-center justify-between gap-3 px-4 py-3">
      <div class="flex items-center gap-2.5">
        <span
          class="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-[var(--primary)]/14 text-[var(--primary)]"
        >
          <ScrollText class="h-4 w-4" />
        </span>
        <div>
          <h2 class="text-[14px] font-semibold">运维大日志分析</h2>
          <p class="text-[11px] text-[var(--muted-foreground)]">
            单遍流式分钟级 ERROR 尖峰 · 多行异常栈 TOP-N 聚合 · O(log N) 时间窗二分切片 · TraceId
            抽丝
          </p>
        </div>
      </div>

      <div class="flex items-center gap-1 rounded-lg bg-[var(--muted)]/60 p-1 text-[12px]">
        <button
          type="button"
          class="min-h-7 cursor-pointer rounded-md px-3 py-1 transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :class="
            activeTab === 'analyze'
              ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
          "
          @click="activeTab = 'analyze'"
        >
          <Activity class="mr-1 inline h-3.5 w-3.5" />
          尖峰与异常聚合
        </button>
        <button
          type="button"
          class="min-h-7 cursor-pointer rounded-md px-3 py-1 transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :class="
            activeTab === 'slice'
              ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
          "
          @click="activeTab = 'slice'"
        >
          <Clock class="mr-1 inline h-3.5 w-3.5" />
          时间窗二分切片
        </button>
        <button
          type="button"
          class="min-h-7 cursor-pointer rounded-md px-3 py-1 transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          :class="
            activeTab === 'trace'
              ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
          "
          @click="activeTab = 'trace'"
        >
          <Filter class="mr-1 inline h-3.5 w-3.5" />
          TraceId 链路抽丝
        </button>
      </div>
    </div>

    <!-- Tab 1: 诊断 -->
    <template v-if="activeTab === 'analyze'">
      <section class="ot-card flex flex-wrap items-center justify-between gap-3 p-4">
        <div class="flex items-center gap-3 text-[12px]">
          <label class="flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <span>异常指纹 TOP-N</span>
            <input
              v-model.number="topN"
              type="number"
              min="5"
              max="100"
              class="ot-input h-7 w-20 font-mono tabular"
            />
          </label>
          <span v-if="report" class="font-mono text-[11px] text-[var(--muted-foreground)] tabular">
            跨度 {{ report.firstTimestamp || '-' }} → {{ report.lastTimestamp || '-' }} ·
            {{ report.elapsedMs }}ms
          </span>
        </div>
        <div class="flex items-center gap-2">
          <UiButton v-if="report" variant="secondary" size="sm" @click="exportLogReportMd">
            <Download class="h-3.5 w-3.5" />
            导出报告 (.md)
          </UiButton>
          <UiButton variant="primary" size="sm" :disabled="!filePath || busy" @click="runAnalyze">
            <Play class="h-3.5 w-3.5" />
            开始单遍流式诊断
          </UiButton>
        </div>
      </section>

      <section v-if="!report" class="ot-card grid grid-cols-1 gap-3 p-4 text-[12px] sm:grid-cols-3">
        <div class="ot-tile flex flex-col gap-1">
          <div class="font-medium text-[var(--foreground)]">1. 分钟级 ERROR 尖峰</div>
          <p class="text-[11px] text-[var(--muted-foreground)]">
            单遍流式扫描统计每分钟 ERROR/WARN 数量，点击异常分钟一键预填时间窗切片。
          </p>
        </div>
        <div class="ot-tile flex flex-col gap-1">
          <div class="font-medium text-[var(--foreground)]">2. 多行异常栈 TOP-N</div>
          <p class="text-[11px] text-[var(--muted-foreground)]">
            自动将 Java/Go/Python 跨行堆栈归并为异常指纹，支持展开完整堆栈与行号跳转。
          </p>
        </div>
        <div class="ot-tile flex flex-col gap-1">
          <div class="font-medium text-[var(--foreground)]">3. 二分切片 &amp; 链路抽丝</div>
          <p class="text-[11px] text-[var(--muted-foreground)]">
            几十 GB 有序日志 O(log N) 毫秒级切片，或按 TraceId 完整抽出关联多行事件。
          </p>
        </div>
      </section>

      <template v-if="report">
        <div class="grid grid-cols-2 gap-3 sm:grid-cols-5">
          <div class="ot-card p-3">
            <div class="text-[11px] text-[var(--muted-foreground)]">日志事件总数</div>
            <div class="mt-1 font-mono text-[18px] font-semibold tabular">
              {{ report.totalEvents.toLocaleString() }}
            </div>
          </div>
          <div class="ot-card p-3">
            <div class="text-[11px] text-[var(--destructive)]">ERROR 事件</div>
            <div class="mt-1 font-mono text-[18px] font-semibold text-[var(--destructive)] tabular">
              {{ report.errorEvents.toLocaleString() }}
            </div>
          </div>
          <div class="ot-card p-3">
            <div class="text-[11px] text-[var(--warning)]">WARN 事件</div>
            <div class="mt-1 font-mono text-[18px] font-semibold text-[var(--warning)] tabular">
              {{ report.warnEvents.toLocaleString() }}
            </div>
          </div>
          <div class="ot-card p-3">
            <div class="text-[11px] text-[var(--muted-foreground)]">多行异常栈</div>
            <div class="mt-1 font-mono text-[18px] font-semibold tabular">
              {{ report.multilineEvents.toLocaleString() }}
            </div>
          </div>
          <div class="ot-card p-3">
            <div class="text-[11px] text-[var(--muted-foreground)]">文件体积</div>
            <div class="mt-1 font-mono text-[18px] font-semibold tabular">
              {{ formatBytes(report.fileSizeBytes) }}
            </div>
          </div>
        </div>

        <!-- 分钟级 ERROR 尖峰 -->
        <section v-if="errorBuckets.length > 0" class="ot-card flex flex-col gap-2.5 p-4">
          <div class="flex items-center justify-between">
            <h3 class="text-[13px] font-semibold">分钟级 ERROR 尖峰分布（点击分钟一键切片）</h3>
            <span class="text-[11px] text-[var(--muted-foreground)]">
              展示前 {{ errorBuckets.length }} 个活跃分钟
            </span>
          </div>
          <div class="flex max-h-44 flex-col gap-1.5 overflow-y-auto pr-1">
            <button
              v-for="b in errorBuckets"
              :key="b.minute"
              type="button"
              class="flex cursor-pointer items-center gap-3 rounded-md px-2 py-1 text-left text-[11px] transition hover:bg-[var(--muted)]/60"
              @click="prefillSliceFromBucket(b)"
            >
              <span class="w-32 shrink-0 font-mono text-[var(--muted-foreground)] tabular">
                {{ b.minute }}
              </span>
              <div class="h-2.5 flex-1 overflow-hidden rounded-full bg-[var(--muted)]">
                <div
                  class="h-full rounded-full bg-[var(--destructive)] transition-all"
                  :style="{ width: `${Math.max(3, (b.errorCount / maxMinuteErrors) * 100)}%` }"
                />
              </div>
              <span class="w-24 shrink-0 text-right font-mono text-[var(--destructive)] tabular">
                ERR {{ b.errorCount }}
              </span>
              <span class="w-20 shrink-0 text-right font-mono text-[var(--warning)] tabular">
                WRN {{ b.warnCount }}
              </span>
            </button>
          </div>
        </section>

        <!-- TOP-N 异常指纹 -->
        <section class="ot-card flex flex-col gap-2.5 p-4">
          <h3 class="text-[13px] font-semibold">
            多行异常栈指纹排行（TOP {{ report.topErrors.length }}）
          </h3>
          <div
            v-if="report.topErrors.length === 0"
            class="text-[12px] text-[var(--muted-foreground)]"
          >
            未检测到 ERROR 或异常堆栈事件。
          </div>
          <div v-else class="flex flex-col gap-2">
            <div
              v-for="cluster in report.topErrors"
              :key="cluster.fingerprint"
              class="ot-tile flex flex-col gap-2 p-3"
            >
              <div class="flex items-start justify-between gap-2">
                <button
                  type="button"
                  class="flex-1 cursor-pointer text-left font-mono text-[12px] font-medium text-[var(--foreground)] hover:text-[var(--primary)]"
                  @click="
                    expandedFp = expandedFp === cluster.fingerprint ? null : cluster.fingerprint
                  "
                >
                  {{ cluster.fingerprint }}
                </button>
                <div class="flex shrink-0 items-center gap-2">
                  <UiBadge tone="destructive">{{ cluster.count }} 次</UiBadge>
                  <button
                    type="button"
                    class="cursor-pointer font-mono text-[11px] text-[var(--primary)] hover:underline tabular"
                    @click="emit('jumpToLine', cluster.sampleLine)"
                  >
                    行 #{{ cluster.sampleLine }}
                  </button>
                  <button
                    type="button"
                    class="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded hover:bg-[var(--muted)]"
                    title="复制堆栈样例"
                    @click="copySnippet(cluster.sampleSnippet)"
                  >
                    <Copy class="h-3.5 w-3.5 text-[var(--muted-foreground)]" />
                  </button>
                </div>
              </div>
              <div class="font-mono text-[11px] text-[var(--muted-foreground)] tabular">
                首现 {{ cluster.firstSeen }} · 末现 {{ cluster.lastSeen }}
              </div>
              <pre
                v-if="expandedFp === cluster.fingerprint"
                class="max-h-56 overflow-auto rounded-md bg-[var(--background)] p-2.5 font-mono text-[11px] leading-relaxed text-[var(--foreground)]"
                >{{ cluster.sampleSnippet }}</pre>
            </div>
          </div>
        </section>
      </template>
    </template>

    <!-- Tab 2: 时间窗二分切片 -->
    <section v-if="activeTab === 'slice'" class="ot-card flex flex-col gap-3 p-4">
      <p class="text-[12px] text-[var(--muted-foreground)]">
        对按时间递增的几十 GB 日志执行 O(log N) 字节二分查找，毫秒级定位起止偏移并原子导出切片。
      </p>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 text-[12px]">
        <label class="flex flex-col gap-1">
          <span class="text-[var(--muted-foreground)]">起始时间（如 2026-12-26 02:10:00）</span>
          <input v-model="sliceStart" type="text" class="ot-input font-mono" />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-[var(--muted-foreground)]">结束时间（含，如 2026-12-26 02:15:59）</span>
          <input v-model="sliceEnd" type="text" class="ot-input font-mono" />
        </label>
      </div>
      <div class="flex flex-wrap items-center justify-between gap-2 pt-1 text-[12px]">
        <label class="flex items-center gap-2 text-[var(--muted-foreground)]">
          <input v-model="sliceLinear" type="checkbox" class="accent-[var(--primary)]" />
          <span>日志非严格时间有序时勾选：强制顺序扫描</span>
        </label>
        <UiButton variant="primary" size="sm" :disabled="!filePath || busy" @click="runSlice">
          <Scissors class="h-3.5 w-3.5" />
          选择输出并导出切片
        </UiButton>
      </div>
      <div
        v-if="sliceReport"
        class="ot-tile flex flex-wrap items-center justify-between gap-2 px-3 py-2 font-mono text-[11px] tabular"
      >
        <span>
          {{ sliceReport.usedBinarySearch ? '二分查找命中' : '顺序扫描' }} · 导出
          {{ sliceReport.matchedLines }} 行（{{ formatBytes(sliceReport.outputBytes) }}）·
          {{ sliceReport.elapsedMs }}ms
        </span>
        <button
          type="button"
          class="cursor-pointer text-[var(--primary)] hover:underline"
          @click="revealInFolder(sliceReport.outputPath)"
        >
          在访达/资源管理器中定位
        </button>
      </div>
    </section>

    <!-- Tab 3: TraceId 抽丝 -->
    <section v-if="activeTab === 'trace'" class="ot-card flex flex-col gap-3 p-4">
      <p class="text-[12px] text-[var(--muted-foreground)]">
        以多行日志事件为单位流式抽丝：任意一行命中关键词，整条多行异常栈都会完整保留导出。
      </p>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 text-[12px]">
        <label class="flex flex-col gap-1 sm:col-span-2">
          <span class="text-[var(--muted-foreground)]">
            TraceId / JobInstanceId / 线程名（多个用逗号分隔，OR 匹配）
          </span>
          <input
            v-model="traceKeywords"
            type="text"
            placeholder="例如 traceId=9f8a12, jobInstance=1024, worker-3"
            class="ot-input font-mono"
          />
        </label>
        <div class="flex flex-wrap items-center gap-2">
          <span class="text-[var(--muted-foreground)]">级别过滤（不选=全部）：</span>
          <button
            v-for="lv in ['ERROR', 'WARN', 'INFO', 'DEBUG'] as LogLevel[]"
            :key="lv"
            type="button"
            class="cursor-pointer rounded-md border px-2 py-0.5 font-mono text-[11px] transition"
            :class="
              traceLevels.includes(lv)
                ? 'border-[var(--primary)] bg-[var(--primary)]/14 text-[var(--primary)]'
                : 'border-[var(--border)] text-[var(--muted-foreground)]'
            "
            @click="toggleLevel(lv)"
          >
            {{ lv }}
          </button>
        </div>
        <div class="flex items-center gap-3">
          <label class="flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <input v-model="traceIgnoreCase" type="checkbox" class="accent-[var(--primary)]" />
            <span>忽略大小写</span>
          </label>
          <label class="flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <span>最多事件数（0=不限）</span>
            <input
              v-model.number="traceMaxEvents"
              type="number"
              min="0"
              class="ot-input h-7 w-24 font-mono tabular"
            />
          </label>
        </div>
      </div>
      <div class="flex items-center justify-between pt-1">
        <div
          v-if="traceReport"
          class="font-mono text-[11px] text-[var(--muted-foreground)] tabular"
        >
          命中 {{ traceReport.matchedEvents }} 事件（{{ traceReport.writtenLines }} 行）·
          <button
            type="button"
            class="cursor-pointer text-[var(--primary)] hover:underline"
            @click="revealInFolder(traceReport.outputPath)"
          >
            定位文件
          </button>
        </div>
        <span v-else />
        <UiButton
          variant="primary"
          size="sm"
          :disabled="!filePath || busy"
          @click="runTraceExtract"
        >
          <Filter class="h-3.5 w-3.5" />
          选择输出并抽丝导出
        </UiButton>
      </div>
    </section>
  </div>
</template>
