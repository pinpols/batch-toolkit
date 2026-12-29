<script setup lang="ts">
import { ref, watch } from 'vue'
import { Filter, Scissors } from 'lucide-vue-next'

import UiButton from '@/components/ui/UiButton.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, pickSavePath, revealInFolder } from '@/lib/ipc'
import { extractLogTrace, sliceLogByTime } from '@/lib/ipcOps'
import type { LogLevel, LogTimeSliceReport, LogTraceExtractReport } from '@/types/ops'
import type { TaskOutcome, TaskProgress } from '@/types/toolkit'

const props = defineProps<{
  tab: 'slice' | 'trace'
  filePath: string
  fileVersion?: number
  busy: boolean
  prefillStart?: string
  prefillEnd?: string
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string, inputPath?: string | null]
  taskProgress: [taskId: string, progress: TaskProgress]
  taskEnd: [taskId: string, outcome?: TaskOutcome]
  notify: [kind: 'info' | 'error', message: string]
}>()

const sliceStart = ref(props.prefillStart ?? '')
const sliceEnd = ref(props.prefillEnd ?? '')
const sliceLinear = ref(false)
const sliceReport = ref<LogTimeSliceReport | null>(null)

const traceKeywords = ref('')
const traceIgnoreCase = ref(false)
const traceLevels = ref<LogLevel[]>([])
const traceMaxEvents = ref(0)
const traceReport = ref<LogTraceExtractReport | null>(null)
let fileEpoch = 0

watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  () => {
    fileEpoch += 1
    sliceStart.value = ''
    sliceEnd.value = ''
    sliceReport.value = null
    traceReport.value = null
  },
)

watch(
  () => [props.prefillStart, props.prefillEnd] as const,
  ([start, end]) => {
    if (start) sliceStart.value = start
    if (end) sliceEnd.value = end
  },
)

function toggleLevel(lv: LogLevel) {
  const idx = traceLevels.value.indexOf(lv)
  if (idx >= 0) traceLevels.value.splice(idx, 1)
  else traceLevels.value.push(lv)
}

async function runSlice() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  if (!sliceStart.value.trim() || !sliceEnd.value.trim()) {
    emit('notify', 'error', '请填写起始与结束时间（例如 2026-12-26 02:10:00）')
    return
  }
  const epoch = fileEpoch
  const out = await pickSavePath(deriveSiblingPath(targetPath, 'slice'))
  if (!out || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  sliceReport.value = null
  const taskId = createTaskId('log_slice')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在定位时间窗并流式导出日志切片…', targetPath)
  try {
    const res = await sliceLogByTime(
      taskId,
      targetPath,
      out,
      {
        startTime: sliceStart.value.trim(),
        endTime: sliceEnd.value.trim(),
        forceLinear: sliceLinear.value,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `切片完成（${res.usedBinarySearch ? '二分查找命中' : '顺序扫描'}）：导出 ${res.matchedLines} 行（${formatBytes(res.outputBytes)}），耗时 ${res.elapsedMs}ms`
    outcome = { status: 'success', summary: msg, outputPath: res.outputPath }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    sliceReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runTraceExtract() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const keywords = traceKeywords.value
    .split(/[,，\n]/)
    .map((s) => s.trim())
    .filter(Boolean)
  if (keywords.length === 0 && traceLevels.value.length === 0) {
    emit('notify', 'error', '请输入至少一个 traceId / 关键词，或勾选目标日志级别')
    return
  }
  const epoch = fileEpoch
  const out = await pickSavePath(deriveSiblingPath(targetPath, 'trace'))
  if (!out || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  traceReport.value = null
  const taskId = createTaskId('log_trace')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在按多行事件流式抽丝链路日志…', targetPath)
  try {
    const res = await extractLogTrace(
      taskId,
      targetPath,
      out,
      {
        keywords,
        ignoreCase: traceIgnoreCase.value,
        levels: traceLevels.value,
        maxEvents: Math.max(0, traceMaxEvents.value),
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `提取完成：命中 ${res.matchedEvents} 条多行事件（${res.writtenLines} 行），耗时 ${res.elapsedMs}ms`
    outcome = { status: 'success', summary: msg, outputPath: res.outputPath }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    traceReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}
</script>

<template>
  <!-- Tab 2: 时间窗切片 -->
  <section v-if="tab === 'slice'" class="ot-card flex flex-col gap-3.5 p-4">
    <div
      class="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
    >
      <div>
        <h3 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
          时间窗切片
        </h3>
        <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
          按起止时间二分定位大日志起止偏移，快速导出时间段切片
        </p>
      </div>
      <UiButton
        variant="primary"
        size="sm"
        :disabled="!filePath || busy"
        :title="!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined"
        @click="runSlice"
      >
        <Scissors class="h-3.5 w-3.5" />
        导出切片
      </UiButton>
    </div>

    <div class="grid grid-cols-1 gap-3 text-xs @2xl:grid-cols-2">
      <label class="flex flex-col gap-1">
        <span class="text-[var(--muted-foreground)]">起始时间</span>
        <input
          v-model="sliceStart"
          type="text"
          placeholder="例如 2026-12-26 02:10:00"
          class="ot-input font-mono"
        />
      </label>
      <label class="flex flex-col gap-1">
        <span class="text-[var(--muted-foreground)]">结束时间（含）</span>
        <input
          v-model="sliceEnd"
          type="text"
          placeholder="例如 2026-12-26 02:15:59"
          class="ot-input font-mono"
        />
      </label>
    </div>

    <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
      <label class="inline-flex cursor-pointer items-center gap-1.5 text-[var(--muted-foreground)]">
        <input v-model="sliceLinear" type="checkbox" class="accent-[var(--primary)]" />
        <span>日志非严格时间有序时强制顺序扫描</span>
      </label>
      <div
        v-if="sliceReport"
        class="flex items-center gap-2 font-mono text-[11px] text-[var(--muted-foreground)] tabular"
      >
        <span>
          {{ sliceReport.usedBinarySearch ? '二分命中' : '顺序扫描' }} ·
          {{ sliceReport.matchedLines }} 行（{{ formatBytes(sliceReport.outputBytes) }}）·
          {{ sliceReport.elapsedMs }}ms
        </span>
        <button
          type="button"
          class="cursor-pointer text-[var(--primary)] hover:underline"
          @click="revealInFolder(sliceReport.outputPath)"
        >
          定位文件
        </button>
      </div>
    </div>
  </section>

  <!-- Tab 3: TraceId 链路提取 -->
  <section v-if="tab === 'trace'" class="ot-card flex flex-col gap-3.5 p-4">
    <div
      class="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
    >
      <div>
        <h3 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
          TraceId 链路提取
        </h3>
        <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
          以多行日志事件为单位提取，任意行命中关键词即完整保留异常栈
        </p>
      </div>
      <UiButton
        variant="primary"
        size="sm"
        :disabled="!filePath || busy"
        :title="!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined"
        @click="runTraceExtract"
      >
        <Filter class="h-3.5 w-3.5" />
        导出链路日志
      </UiButton>
    </div>

    <label class="flex flex-col gap-1 text-xs">
      <span class="text-[var(--muted-foreground)]">
        关键词（TraceId / JobInstanceId / 线程名，逗号分隔，OR 匹配）
      </span>
      <input
        v-model="traceKeywords"
        type="text"
        placeholder="例如 traceId=9f8a12, jobInstance=1024, worker-3"
        class="ot-input font-mono"
      />
    </label>

    <div class="flex flex-wrap items-center justify-between gap-3 text-xs">
      <div class="flex flex-wrap items-center gap-1.5">
        <span class="text-[var(--muted-foreground)]">级别过滤</span>
        <button
          v-for="lv in ['ERROR', 'WARN', 'INFO', 'DEBUG'] as LogLevel[]"
          :key="lv"
          type="button"
          class="min-h-6 cursor-pointer rounded-md border px-2 py-0.5 font-mono text-[11px] transition"
          :class="
            traceLevels.includes(lv)
              ? 'border-[var(--primary)]/40 bg-[var(--primary)]/12 text-[var(--primary)]'
              : 'border-[var(--border)] text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
          "
          @click="toggleLevel(lv)"
        >
          {{ lv }}
        </button>
      </div>

      <div class="flex flex-wrap items-center gap-4">
        <label
          class="inline-flex cursor-pointer items-center gap-1.5 text-[var(--muted-foreground)]"
        >
          <input v-model="traceIgnoreCase" type="checkbox" class="accent-[var(--primary)]" />
          <span>忽略大小写</span>
        </label>
        <label class="inline-flex items-center gap-1.5 text-[var(--muted-foreground)]">
          <span>最多事件数</span>
          <input
            v-model.number="traceMaxEvents"
            type="number"
            min="0"
            placeholder="0 = 不限"
            class="ot-input h-7 w-24 font-mono tabular"
          />
        </label>
      </div>
    </div>

    <div
      v-if="traceReport"
      class="flex items-center justify-between rounded-lg bg-[var(--muted)]/50 px-3 py-2 font-mono text-[11px] text-[var(--muted-foreground)] tabular"
    >
      <span>命中 {{ traceReport.matchedEvents }} 条事件（{{ traceReport.writtenLines }} 行）</span>
      <button
        type="button"
        class="cursor-pointer text-[var(--primary)] hover:underline"
        @click="revealInFolder(traceReport.outputPath)"
      >
        定位文件
      </button>
    </div>
  </section>
</template>
