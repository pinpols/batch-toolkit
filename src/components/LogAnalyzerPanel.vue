<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Copy, Download, Play } from 'lucide-vue-next'

import LogSliceTraceTabs from '@/components/LogSliceTraceTabs.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import UiTabs from '@/components/ui/UiTabs.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, pickSavePath, writeTextFile } from '@/lib/ipc'
import { analyzeLogFile } from '@/lib/ipcOps'
import { formatLogAnalyzeReportMarkdown } from '@/lib/reportExport'
import type { LogAnalyzeReport, LogMinuteBucket } from '@/types/ops'
import type { TaskOutcome, TaskProgress } from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  fileVersion?: number
  busy: boolean
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string, inputPath?: string | null]
  taskProgress: [taskId: string, progress: TaskProgress]
  taskEnd: [taskId: string, outcome?: TaskOutcome]
  jumpToLine: [lineNumber: number]
  notify: [kind: 'info' | 'error', message: string]
}>()

const activeTab = ref<'analyze' | 'slice' | 'trace'>('analyze')

// 1. 诊断与时间窗预填
const topN = ref(20)
const report = ref<LogAnalyzeReport | null>(null)
const expandedFp = ref<string | null>(null)
const sliceStart = ref('')
const sliceEnd = ref('')
let analyzeRequestSeq = 0
let activeReportSeq = 0

watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  () => {
    analyzeRequestSeq += 1
    activeReportSeq = 0
    report.value = null
    expandedFp.value = null
    sliceStart.value = ''
    sliceEnd.value = ''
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
  const snapshotReport = report.value
  const snapshotSeq = activeReportSeq
  const out = await pickSavePath(`${deriveSiblingPath(snapshotReport.path, 'log_report')}.md`)
  if (!out || activeReportSeq !== snapshotSeq) return
  try {
    await writeTextFile(out, formatLogAnalyzeReportMarkdown(snapshotReport))
    emit('notify', 'info', `已导出大日志诊断报告：${out}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function runAnalyze() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const taskId = createTaskId('log_analyze')
  const seq = ++analyzeRequestSeq
  activeReportSeq = 0
  report.value = null
  expandedFp.value = null
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式扫描大日志与聚合异常栈…', targetPath)
  try {
    const res = await analyzeLogFile(
      taskId,
      targetPath,
      { topN: topN.value, maxBuckets: 1440 },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `日志诊断完成：${res.totalEvents} 条事件，ERROR ${res.errorEvents}，异常指纹 ${res.topErrors.length} 类`
    outcome = { status: 'success', summary: msg }
    if (seq !== analyzeRequestSeq || props.filePath !== targetPath) return
    report.value = res
    activeReportSeq = seq
    if (res.firstTimestamp && !sliceStart.value) {
      sliceStart.value = res.firstTimestamp
    }
    if (res.lastTimestamp && !sliceEnd.value) {
      sliceEnd.value = res.lastTimestamp
    }
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (seq !== analyzeRequestSeq || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- 统一胶囊子页签 -->
    <UiTabs
      v-model="activeTab"
      :items="[
        { id: 'analyze', label: '尖峰与异常聚合' },
        { id: 'slice', label: '时间窗二分切片' },
        { id: 'trace', label: 'TraceId 链路抽丝' },
      ]"
    />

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

      <section
        v-if="!report"
        class="ot-card grid grid-cols-1 gap-3 p-4 text-[12px] @2xl:grid-cols-3"
      >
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
        <div class="grid grid-cols-2 gap-3 @2xl:grid-cols-5">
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

    <LogSliceTraceTabs
      v-if="activeTab !== 'analyze'"
      :tab="activeTab"
      :file-path="filePath"
      :file-version="fileVersion"
      :busy="busy"
      :prefill-start="sliceStart"
      :prefill-end="sliceEnd"
      @task-start="(id, label, p) => emit('taskStart', id, label, p)"
      @task-progress="(id, p) => emit('taskProgress', id, p)"
      @task-end="(id, o) => emit('taskEnd', id, o)"
      @notify="(k, m) => emit('notify', k, m)"
    />
  </div>
</template>
