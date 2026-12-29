<script setup lang="ts">
import { ref, watch } from 'vue'
import { Download, Plus, Shield, Sparkles, Trash2 } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, generateMockFile, maskFile, pickSavePath, writeTextFile } from '@/lib/ipc'
import type {
  ColumnMaskRule,
  MaskReport,
  MockFormat,
  MockGenerateReport,
  TaskOutcome,
  TaskProgress,
} from '@/types/toolkit'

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

// 离线脱敏多列规则
const maskRules = ref<ColumnMaskRule[]>([
  { columnIndex: 2, strategy: 'NAME' },
  { columnIndex: 3, strategy: 'PHONE' },
  { columnIndex: 4, strategy: 'BANK_CARD' },
])
const maskGenChk = ref(true)
const maskHasHeader = ref(true)
const maskReport = ref<MaskReport | null>(null)
const maskReportContext = ref<{ sourcePath: string; rules: ColumnMaskRule[] } | null>(null)
let maskRequestSeq = 0
let activeReportSeq = 0

watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  () => {
    maskRequestSeq += 1
    activeReportSeq = 0
    maskReport.value = null
    maskReportContext.value = null
  },
)

// 仿真造数参数
const mockFormat = ref<MockFormat>('CSV')
const mockRows = ref(10000)
const mockBadEvery = ref(0)
const mockGenChk = ref(true)
const mockReport = ref<MockGenerateReport | null>(null)

function addMaskRule() {
  const nextCol =
    maskRules.value.length > 0 ? maskRules.value[maskRules.value.length - 1].columnIndex + 1 : 0
  maskRules.value.push({ columnIndex: nextCol, strategy: 'REDACT' })
}

function removeMaskRule(index: number) {
  if (maskRules.value.length <= 1) return
  maskRules.value.splice(index, 1)
}

async function exportMaskAuditReport() {
  if (!maskReport.value || !maskReportContext.value) return
  const snapshotReport = maskReport.value
  const snapshotCtx = maskReportContext.value
  const snapshotSeq = activeReportSeq
  const target = await pickSavePath('mask-audit-report.md')
  if (!target || activeReportSeq !== snapshotSeq) return
  const rulesText = snapshotCtx.rules
    .map((r) => `- 列 \`${r.columnIndex}\` → \`${r.strategy}\``)
    .join('\n')
  const md = [
    '# OttoK 离线脱敏合规审计摘要',
    '',
    `- 脱敏时间：${new Date().toISOString()}`,
    `- 源文件：\`${snapshotCtx.sourcePath}\``,
    `- 脱敏产物：\`${snapshotReport.outputPath}\``,
    `- 伴随 .chk：\`${snapshotReport.chkPath ?? '未生成'}\``,
    `- 总处理行数：${snapshotReport.totalLines.toLocaleString()}`,
    `- 已脱敏单元格：${snapshotReport.maskedCells.toLocaleString()}`,
    '',
    '## 应用的脱敏规则',
    rulesText,
  ].join('\n')
  try {
    await writeTextFile(target, md)
    emit('notify', 'info', `脱敏合规审计报告已导出至：${target}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function runMask() {
  const targetPath = props.filePath
  if (!targetPath || props.busy || maskRules.value.length === 0) return
  const seq = ++maskRequestSeq
  const appliedRules = maskRules.value.map((r) => ({
    columnIndex: Math.max(0, Number(r.columnIndex) || 0),
    strategy: r.strategy,
  }))
  const out = await pickSavePath(deriveSiblingPath(targetPath, 'masked'))
  if (!out || props.busy || seq !== maskRequestSeq || props.filePath !== targetPath) return
  activeReportSeq = 0
  maskReport.value = null
  maskReportContext.value = null
  const taskId = createTaskId('mask')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式执行多列敏感字段离线脱敏…', targetPath)
  try {
    const res = await maskFile(
      taskId,
      targetPath,
      {
        outputPath: out,
        delimiter: props.delimiter ? props.delimiter[0] : ',',
        csvQuoted: true,
        hasHeader: maskHasHeader.value,
        rules: appliedRules,
        generateChk: maskGenChk.value,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const zeroHit = res.maskedCells === 0 && res.totalLines > 0
    const msg = zeroHit
      ? `脱敏完成但命中 0 个单元格（共 ${res.totalLines} 行），请检查列号（0-based）或是否误勾了「首行为表头」`
      : `脱敏完成：已脱敏 ${res.maskedCells.toLocaleString()} 个单元格 → ${res.outputPath}`
    outcome = zeroHit
      ? { status: 'error', message: msg }
      : { status: 'success', summary: msg, outputPath: res.outputPath }
    if (seq !== maskRequestSeq || props.filePath !== targetPath) return
    maskReport.value = res
    maskReportContext.value = { sourcePath: targetPath, rules: appliedRules }
    activeReportSeq = seq
    emit('notify', zeroHit ? 'error' : 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (seq !== maskRequestSeq || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runMock() {
  if (props.busy) return
  const defaultName = mockFormat.value === 'CSV' ? 'mock_orders.csv' : 'mock_orders.dat'
  const out = await pickSavePath(defaultName)
  if (!out || props.busy) return
  mockReport.value = null
  const taskId = createTaskId('mock')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, `正在流式生成 ${mockRows.value.toLocaleString()} 行仿真测试文件…`, null)
  try {
    mockReport.value = await generateMockFile(
      taskId,
      {
        outputPath: out,
        format: mockFormat.value,
        rowCount: Math.max(1, Number(mockRows.value) || 1000),
        delimiter: props.delimiter ? props.delimiter[0] : ',',
        badRowEvery: Math.max(0, Number(mockBadEvery.value) || 0),
        generateChk: mockGenChk.value,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `仿真文件已生成：${formatBytes(mockReport.value.byteSize)}（共 ${mockReport.value.totalLines.toLocaleString()} 行）`
    outcome = { status: 'success', summary: msg, outputPath: mockReport.value.outputPath }
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
    <section
      class="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div>
        <div
          class="mb-3.5 flex items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
        >
          <div class="min-w-0">
            <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              敏感信息脱敏
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              本地一键隐藏姓名、手机号、银行卡等隐私内容，数据不上传
            </p>
          </div>
          <UiButton
            variant="primary"
            size="sm"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            :title="!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined"
            @click="runMask"
          >
            <Shield class="h-3.5 w-3.5" /> 开始脱敏
          </UiButton>
        </div>

        <div class="flex flex-col gap-2">
          <div
            v-for="(rule, idx) in maskRules"
            :key="idx"
            class="grid grid-cols-[1.5rem_4.5rem_1fr_1.75rem] items-center gap-2 text-xs"
          >
            <span class="text-[var(--muted-foreground)]">列</span>
            <input
              v-model.number="rule.columnIndex"
              type="number"
              min="0"
              class="ot-input w-full tabular"
            />
            <select v-model="rule.strategy" class="ot-select w-full">
              <option value="NAME">姓名 (张*)</option>
              <option value="PHONE">手机号 (138****5678)</option>
              <option value="BANK_CARD">银行卡 (6222 **** **** 7890)</option>
              <option value="ID_CARD">身份证 (1101**********1234)</option>
              <option value="EMAIL">邮箱 (a***@domain.com)</option>
              <option value="HASH_SHA256">SHA-256 哈希</option>
              <option value="REDACT">全遮蔽 (***)</option>
            </select>
            <button
              type="button"
              class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--destructive)] disabled:opacity-30"
              :disabled="maskRules.length <= 1"
              title="删除规则"
              @click="removeMaskRule(idx)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      <div>
        <div
          class="mt-3.5 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)]/50 pt-3 text-xs"
        >
          <UiButton size="sm" variant="ghost" @click="addMaskRule">
            <Plus class="h-3.5 w-3.5" /> 添加脱敏列
          </UiButton>
          <div class="flex flex-wrap items-center gap-3">
            <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input v-model="maskHasHeader" type="checkbox" class="accent-[var(--primary)]" />
              <span>首行为表头（跳过首行）</span>
            </label>
            <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input v-model="maskGenChk" type="checkbox" class="accent-[var(--primary)]" />
              <span>同时生成 .chk</span>
            </label>
          </div>
        </div>

        <div
          v-if="maskReport"
          class="mt-2.5 flex flex-wrap items-center justify-between gap-2 text-xs"
        >
          <div class="flex min-w-0 items-center gap-2">
            <UiBadge tone="success">脱敏 {{ maskReport.maskedCells.toLocaleString() }} 处</UiBadge>
            <span class="truncate font-mono text-[11px] text-[var(--muted-foreground)]">
              {{ maskReport.outputPath }}
            </span>
          </div>
          <UiButton size="sm" variant="ghost" @click="exportMaskAuditReport">
            <Download class="h-3.5 w-3.5" /> 导出审计报告
          </UiButton>
        </div>
      </div>
    </section>

    <section
      class="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div>
        <div
          class="mb-3.5 flex items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
        >
          <div class="min-w-0">
            <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              生成测试样本文件
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              快速生成指定行数的模拟数据，可选按比例插入异常行和 .chk
            </p>
          </div>
          <UiButton
            variant="primary"
            size="sm"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy"
            @click="runMock"
          >
            <Sparkles class="h-3.5 w-3.5" /> 生成样本
          </UiButton>
        </div>

        <div class="grid grid-cols-2 gap-3 text-xs">
          <label class="flex flex-col gap-1 text-[var(--muted-foreground)]">
            <span>输出格式</span>
            <select v-model="mockFormat" class="ot-select w-full">
              <option value="CSV">CSV</option>
              <option value="FIXED_WIDTH">定长 (48B)</option>
            </select>
          </label>
          <label class="flex flex-col gap-1 text-[var(--muted-foreground)]">
            <span>生成行数</span>
            <input
              v-model.number="mockRows"
              type="number"
              min="1"
              class="ot-input w-full tabular"
            />
          </label>
          <label class="col-span-2 flex flex-col gap-1 text-[var(--muted-foreground)]">
            <span>每隔多少行插入 1 条异常行（0 为不插入）</span>
            <input
              v-model.number="mockBadEvery"
              type="number"
              min="0"
              class="ot-input w-full tabular"
            />
          </label>
        </div>
      </div>

      <div>
        <div
          class="mt-3.5 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)]/50 pt-3 text-xs"
        >
          <div class="flex items-center gap-1">
            <UiButton size="sm" variant="ghost" @click="mockRows = 10000">1 万行</UiButton>
            <UiButton size="sm" variant="ghost" @click="mockRows = 100000">10 万行</UiButton>
          </div>
          <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
            <input v-model="mockGenChk" type="checkbox" class="accent-[var(--primary)]" />
            <span>附带生成 .chk</span>
          </label>
        </div>

        <div v-if="mockReport" class="mt-2.5 flex flex-wrap gap-2 text-xs">
          <UiBadge tone="success">{{ formatBytes(mockReport.byteSize) }}</UiBadge>
          <UiBadge v-if="mockReport.injectedBadLines > 0" tone="warning">
            注入坏行 {{ mockReport.injectedBadLines }}
          </UiBadge>
        </div>
      </div>
    </section>
  </div>
</template>
