<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Download, FolderOpen, GitCompareArrows } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { deriveSiblingPath, formatDuration } from '@/lib/format'
import { createTaskId, pickLocalFile, pickSavePath, reconcileFiles, writeTextFile } from '@/lib/ipc'
import { formatReconcileReportMarkdown } from '@/lib/reportExport'
import type { ReconcileReport, TaskOutcome, TaskProgress } from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string, inputPath?: string | null]
  taskProgress: [taskId: string, progress: TaskProgress]
  taskEnd: [taskId: string, outcome?: TaskOutcome]
  notify: [kind: 'info' | 'error', message: string]
}>()

const rightPath = ref('')
const rightFileVersion = ref(0)
const keyColumn = ref('0')
const ignoreColumnsRaw = ref('')
const amountColumnRaw = ref('')
const amountTolerance = ref('')
const skipHeader = ref(true)
const report = ref<ReconcileReport | null>(null)
const reportSignature = ref<string | null>(null)
let reconcileRequestSeq = 0
let activeReportSeq = 0

const currentInputSignature = computed(() =>
  JSON.stringify({
    leftVersion: props.fileVersion ?? 0,
    leftPath: props.filePath,
    rightVersion: rightFileVersion.value,
    rightPath: rightPath.value.trim(),
    delimiter: props.delimiter ? props.delimiter[0] : ',',
    keyColumn: keyColumn.value.trim(),
    ignoreColumns: ignoreColumnsRaw.value.trim(),
    amountColumn: amountColumnRaw.value.trim(),
    amountTolerance: amountTolerance.value.trim(),
    skipHeader: skipHeader.value,
  }),
)

const isReportCurrent = computed(() =>
  Boolean(report.value && reportSignature.value === currentInputSignature.value),
)

// 输入路径、文件版本或任意对账参数变动后立即作废旧报告与在途响应，防止错误导出或过期回写
watch(currentInputSignature, () => {
  reconcileRequestSeq += 1
  activeReportSeq = 0
  report.value = null
  reportSignature.value = null
})

function parseIndexList(raw: string): number[] {
  return raw
    .split(',')
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
    .map((s) => Number(s))
    .filter((n) => Number.isInteger(n) && n >= 0)
}

function diffKindLabel(kind: string): string {
  if (kind === 'VALUE_MISMATCH') return '内容不一致'
  if (kind === 'LEFT_ONLY') return '仅左侧存在'
  return '仅右侧存在'
}

async function exportReconcileMd() {
  if (!isReportCurrent.value || !report.value) return
  const snapshotReport = report.value
  const snapshotSignature = reportSignature.value
  const snapshotReportSeq = activeReportSeq
  const out = await pickSavePath(
    `${deriveSiblingPath(snapshotReport.leftFile, 'reconcile_report')}.md`,
  )
  if (!out) return
  if (
    activeReportSeq !== snapshotReportSeq ||
    reportSignature.value !== snapshotSignature ||
    currentInputSignature.value !== snapshotSignature
  ) {
    return
  }
  try {
    await writeTextFile(out, formatReconcileReportMarkdown(snapshotReport))
    emit('notify', 'info', `已导出对账诊断报告：${out}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function pickRightFile() {
  const selected = await pickLocalFile()
  if (selected) {
    // 同路径重新选择文件也视为新文件版本，立即作废旧对账报告
    rightPath.value = selected
    rightFileVersion.value += 1
  }
}

async function runReconcile(withExport = false) {
  const leftFile = props.filePath
  const rightFile = rightPath.value.trim()
  if (!leftFile || !rightFile || props.busy) return
  const signature = currentInputSignature.value
  const seq = ++reconcileRequestSeq
  const parsedKeys = parseIndexList(keyColumn.value)
  const parsedIgnores = parseIndexList(ignoreColumnsRaw.value)
  const amtCol = amountColumnRaw.value.trim() ? Number(amountColumnRaw.value.trim()) : null
  const options = {
    delimiter: props.delimiter ? props.delimiter[0] : ',',
    csvQuoted: true,
    keyColumn: parsedKeys.length === 1 ? parsedKeys[0] : null,
    keyColumns: parsedKeys.length > 1 ? parsedKeys : [],
    ignoreColumns: parsedIgnores,
    amountColumn: amtCol !== null && Number.isInteger(amtCol) && amtCol >= 0 ? amtCol : null,
    amountTolerance: amountTolerance.value.trim() || null,
    skipHeader: skipHeader.value,
    maxDiffs: 100,
    maxKeys: null,
    exportDiffPath: null as string | null,
  }
  if (withExport) {
    const exportDiffPath = await pickSavePath('reconcile-diff.csv')
    if (
      !exportDiffPath ||
      props.busy ||
      seq !== reconcileRequestSeq ||
      currentInputSignature.value !== signature
    ) {
      return
    }
    options.exportDiffPath = exportDiffPath
  }
  // 每次正式发起新一轮对账即刻作废上一份报告，避免二次执行失败后仍可导出旧报告
  activeReportSeq = 0
  report.value = null
  reportSignature.value = null
  const taskId = createTaskId('reconcile')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式执行双文件离线对账…', leftFile)
  try {
    const res = await reconcileFiles(taskId, leftFile, rightFile, options, (p) =>
      emit('taskProgress', taskId, p),
    )
    const summary = res.identical
      ? `对账完全一致（${res.matchedCount.toLocaleString()} 条，耗时 ${formatDuration(res.elapsedMs)}）`
      : `发现差异：左多 ${res.leftOnlyCount} / 右多 ${res.rightOnlyCount} / 内容不符 ${res.mismatchCount}`
    outcome = res.identical
      ? { status: 'success', summary, outputPath: res.exportedPath }
      : { status: 'error', message: summary }
    if (seq !== reconcileRequestSeq || currentInputSignature.value !== signature) return
    report.value = res
    reportSignature.value = signature
    activeReportSeq = seq
    emit('notify', res.identical ? 'info' : 'error', summary)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (seq !== reconcileRequestSeq || currentInputSignature.value !== signature) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div
        class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
      >
        <div>
          <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
            双文件离线对账
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            按主键或整行逐条核对左右文件，识别多出、缺失与内容差异
          </p>
        </div>
        <div class="flex flex-wrap items-center gap-2.5">
          <label
            class="inline-flex h-7 cursor-pointer items-center gap-1.5 text-xs text-[var(--muted-foreground)]"
          >
            <input v-model="skipHeader" type="checkbox" class="accent-[var(--primary)]" />
            <span>跳过首行表头</span>
          </label>
          <UiButton
            size="sm"
            class="shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath || !rightPath.trim()"
            :title="!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined"
            @click="runReconcile(true)"
          >
            <Download class="h-3.5 w-3.5" /> 导出差异
          </UiButton>
          <UiButton
            variant="primary"
            size="sm"
            class="shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath || !rightPath.trim()"
            :title="!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined"
            @click="runReconcile(false)"
          >
            <GitCompareArrows class="h-3.5 w-3.5" /> 开始对比
          </UiButton>
        </div>
      </div>

      <div class="flex flex-col gap-3">
        <!-- 对称双列文件槽：与下方 4 列参数栅格严格 2+2 对齐 -->
        <div class="grid grid-cols-1 gap-3 @xl:grid-cols-2">
          <div class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>左侧基准文件（当前打开）</span>
            <div
              class="flex h-8 items-center truncate rounded-lg border border-[var(--border)] bg-[var(--muted)]/40 px-2.5 font-mono text-xs"
              :class="filePath ? 'text-[var(--foreground)]' : 'text-[var(--muted-foreground)]/80'"
              :title="filePath || '请先在顶栏打开或拖入左侧基准文件'"
            >
              <span class="truncate">{{ filePath || '尚未打开文件（拖入或 ⌘O 选择）' }}</span>
            </div>
          </div>

          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>右侧对比文件</span>
            <div class="flex items-center gap-2">
              <input
                v-model="rightPath"
                class="ot-input h-8 min-w-0 flex-1"
                placeholder="选择或粘贴右侧文件路径"
              />
              <UiButton size="md" class="shrink-0" @click="pickRightFile">
                <FolderOpen class="h-3.5 w-3.5" /> 选择
              </UiButton>
            </div>
          </label>
        </div>

        <div class="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>匹配主键列（多列用逗号）</span>
            <input v-model="keyColumn" class="ot-input w-full" placeholder="留空按整行对比" />
          </label>
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>跳过不对比的列</span>
            <input v-model="ignoreColumnsRaw" class="ot-input w-full" placeholder="选填，如 5,6" />
          </label>
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>允许误差的金额列</span>
            <input v-model="amountColumnRaw" class="ot-input w-full" placeholder="选填，如 3" />
          </label>
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>最大允许误差</span>
            <input v-model="amountTolerance" class="ot-input w-full" placeholder="选填，如 0.01" />
          </label>
        </div>
      </div>
    </section>

    <section
      v-if="report && isReportCurrent"
      class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <span class="text-xs font-medium text-[var(--foreground)]">对账结果汇总</span>
          <UiBadge
            v-if="(report.duplicateLeftKeys ?? 0) > 0 || (report.duplicateRightKeys ?? 0) > 0"
            tone="warning"
          >
            重复主键：左 {{ (report.duplicateLeftKeys ?? 0).toLocaleString() }} / 右
            {{ (report.duplicateRightKeys ?? 0).toLocaleString() }}
          </UiBadge>
        </div>
        <UiButton variant="secondary" size="sm" @click="exportReconcileMd">
          <Download class="h-3.5 w-3.5" /> 导出报告 (.md)
        </UiButton>
      </div>
      <div class="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
        <div class="ot-tile">
          <div class="text-[11px] text-[var(--muted-foreground)]">完全一致</div>
          <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--success)]">
            {{ report.matchedCount.toLocaleString() }}
          </div>
        </div>
        <div class="ot-tile">
          <div class="text-[11px] text-[var(--muted-foreground)]">仅左侧存在</div>
          <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--warning)]">
            {{ report.leftOnlyCount.toLocaleString() }}
          </div>
        </div>
        <div class="ot-tile">
          <div class="text-[11px] text-[var(--muted-foreground)]">仅右侧存在</div>
          <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--warning)]">
            {{ report.rightOnlyCount.toLocaleString() }}
          </div>
        </div>
        <div class="ot-tile">
          <div class="text-[11px] text-[var(--muted-foreground)]">内容不一致</div>
          <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--destructive)]">
            {{ report.mismatchCount.toLocaleString() }}
          </div>
        </div>
      </div>

      <div v-if="report.diffs.length > 0" class="mt-3 overflow-x-auto">
        <table class="w-full border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border)] text-[var(--muted-foreground)]">
              <th class="py-2 pr-3 font-medium">差异类型</th>
              <th class="py-2 pr-3 font-medium">主键</th>
              <th class="py-2 pr-3 font-medium">左行 / 右行</th>
              <th class="py-2 font-medium">说明</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="(item, idx) in report.diffs"
              :key="`${item.key}-${idx}`"
              class="border-b border-[var(--border)]/60"
            >
              <td class="py-1.5 pr-3">
                <UiBadge
                  :tone="item.kind === 'VALUE_MISMATCH' ? 'destructive' : 'warning'"
                  :title="item.kind"
                >
                  {{ diffKindLabel(item.kind) }}
                </UiBadge>
              </td>
              <td class="py-1.5 pr-3 font-mono">{{ item.key }}</td>
              <td class="py-1.5 pr-3 font-mono tabular">
                {{ item.leftLine ?? '-' }} / {{ item.rightLine ?? '-' }}
              </td>
              <td class="py-1.5">{{ item.detail }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>
