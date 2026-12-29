<script setup lang="ts">
import { ref, watch } from 'vue'
import { Columns3, Plus, Split, Trash2, Wrench } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { deriveSiblingPath } from '@/lib/format'
import { createTaskId, pickLocalDirectory, pickSavePath, revealInFolder } from '@/lib/ipc'
import {
  alignDelimitedFile,
  checkOrAlignFixedWidth,
  convertFixedDelimited,
  splitByColumn,
} from '@/lib/ipcOps'
import type {
  ByteWidthEncoding,
  ColumnSplitReport,
  DelimitedAlignReport,
  FixedConvertDirection,
  FixedConvertReport,
  FixedFieldSpec,
  FixedWidthReport,
  OverflowPolicy,
} from '@/types/ops'
import type { TaskOutcome, TaskProgress } from '@/types/toolkit'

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

// 1. 分隔符列数对齐
const expectedColumns = ref(6)
const padValue = ref('')
const overflowPolicy = ref<OverflowPolicy>('MERGE_LAST')
const keepHeader = ref(true)
const alignReport = ref<DelimitedAlignReport | null>(null)

// 2. 定长字段检测 / 对齐 / 互转
const fixedEncoding = ref<ByteWidthEncoding>('GBK')
const fixedTruncate = ref(true)
const fixedFields = ref<FixedFieldSpec[]>([
  { name: 'acct_no', width: 16, align: 'LEFT', padChar: ' ' },
  { name: 'cust_name', width: 12, align: 'LEFT', padChar: ' ' },
  { name: 'amount', width: 12, align: 'RIGHT', padChar: '0' },
])
const fixedReport = ref<FixedWidthReport | null>(null)
const fixedConvertDir = ref<FixedConvertDirection>('FIXED_TO_DELIMITED')
const fixedConvertHeader = ref(true)
const fixedConvertReport = ref<FixedConvertReport | null>(null)

// 3. 按列值分组拆分
const splitColIndex = ref(1)
const splitColHasHeader = ref(true)
const splitColPrefix = ref('group_')
const splitColReport = ref<ColumnSplitReport | null>(null)
let fileEpoch = 0

watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  () => {
    fileEpoch += 1
    alignReport.value = null
    fixedReport.value = null
    fixedConvertReport.value = null
    splitColReport.value = null
  },
)

function sanitizedFixedFields(): FixedFieldSpec[] {
  return fixedFields.value.map((f) => ({
    ...f,
    name: f.name.trim() || 'col',
    width: Math.max(1, Math.floor(f.width || 1)),
    padChar: f.padChar && f.padChar.length > 0 ? f.padChar.charAt(0) : ' ',
  }))
}

function addFixedField() {
  fixedFields.value.push({
    name: `col_${fixedFields.value.length + 1}`,
    width: 10,
    align: 'LEFT',
    padChar: ' ',
  })
}

function removeFixedField(idx: number) {
  if (fixedFields.value.length > 1) {
    fixedFields.value.splice(idx, 1)
  }
}

async function runDelimitedAlign() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const epoch = fileEpoch
  const out = await pickSavePath(deriveSiblingPath(targetPath, 'aligned'))
  if (!out || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  alignReport.value = null
  const taskId = createTaskId('align')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式对齐分隔符列数…', targetPath)
  try {
    const res = await alignDelimitedFile(
      taskId,
      targetPath,
      out,
      {
        delimiter: props.delimiter || ',',
        expectedColumns: Math.max(1, expectedColumns.value),
        csvQuoted: true,
        keepHeader: keepHeader.value,
        padValue: padValue.value,
        overflowPolicy: overflowPolicy.value,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `列数对齐完成：补列 ${res.paddedLines} 行，多列修复 ${res.overflowFixedLines} 行`
    outcome = { status: 'success', summary: msg, outputPath: res.outputPath }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    alignReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runFixedWidth(withOutput: boolean) {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const epoch = fileEpoch
  let out: string | null = null
  if (withOutput) {
    out = await pickSavePath(deriveSiblingPath(targetPath, 'fixed_aligned'))
    if (!out || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  }
  fixedReport.value = null
  const taskId = createTaskId('fixed')
  let outcome: TaskOutcome | undefined
  emit(
    'taskStart',
    taskId,
    withOutput ? '正在流式对齐定长文件…' : '正在流式检测定长字节宽…',
    targetPath,
  )
  try {
    const res = await checkOrAlignFixedWidth(
      taskId,
      targetPath,
      out,
      {
        fields: sanitizedFixedFields(),
        encoding: fixedEncoding.value,
        truncateOverflow: fixedTruncate.value,
        maxIssues: 30,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `定长检测完成（期望 ${res.expectedLineBytes}B）：合格 ${res.validLines} 行，偏短 ${res.shortLines}，偏长 ${res.longLines}`
    outcome = { status: 'success', summary: msg, outputPath: res.outputPath }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    fixedReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runFixedConvert() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const epoch = fileEpoch
  const suffix = fixedConvertDir.value === 'FIXED_TO_DELIMITED' ? 'from_fixed' : 'to_fixed'
  const out = await pickSavePath(deriveSiblingPath(targetPath, suffix))
  if (!out || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  fixedConvertReport.value = null
  const taskId = createTaskId('fixed_convert')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式执行定长与分隔符互转…', targetPath)
  try {
    const res = await convertFixedDelimited(
      taskId,
      targetPath,
      out,
      {
        direction: fixedConvertDir.value,
        fields: sanitizedFixedFields(),
        delimiter: props.delimiter || ',',
        encoding: fixedEncoding.value,
        csvQuoted: true,
        hasHeader: fixedConvertHeader.value,
        trimPadding: true,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `互转完成：处理 ${res.processedLines} 行，超长安全截断 ${res.truncatedFields} 字段`
    outcome = { status: 'success', summary: msg, outputPath: res.outputPath }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    fixedConvertReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runSplitByColumn() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const epoch = fileEpoch
  const dir = await pickLocalDirectory()
  if (!dir || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  splitColReport.value = null
  const taskId = createTaskId('split_col')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在按列值流式分组拆分…', targetPath)
  try {
    const res = await splitByColumn(
      taskId,
      targetPath,
      dir,
      {
        delimiter: props.delimiter || ',',
        columnIndex: Math.max(1, splitColIndex.value),
        csvQuoted: true,
        hasHeader: splitColHasHeader.value,
        filePrefix: splitColPrefix.value || 'part_',
        maxOpenFiles: 64,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `分组拆分完成：共生成 ${res.groupCount} 个分组文件（${res.totalDataLines} 行数据）`
    outcome = { status: 'success', summary: msg, outputPath: res.outputDir }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    splitColReport.value = res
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
  <div class="grid grid-cols-1 gap-3 @3xl:grid-cols-2">
    <!-- 1. 分隔符列数对齐修复 -->
    <section class="ot-card flex flex-col justify-between gap-2.5 p-3">
      <div>
        <div
          class="mb-2.5 flex items-center justify-between gap-2 border-b border-[var(--border)]/60 pb-2"
        >
          <div class="min-w-0">
            <h2 class="flex items-center gap-1.5 text-[13px] font-semibold tracking-tight">
              <Columns3 class="h-3.5 w-3.5 text-[var(--primary)]" />
              分隔符列数对齐修复
            </h2>
            <p class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
              缺列自动补齐填充值/空分隔符，多列支持合并末列或截断
            </p>
          </div>
          <UiButton
            variant="primary"
            size="sm"
            class="shrink-0 whitespace-nowrap"
            :disabled="!filePath || busy"
            @click="runDelimitedAlign"
          >
            <Wrench class="h-3.5 w-3.5" />
            对齐输出
          </UiButton>
        </div>
        <div class="grid grid-cols-2 gap-2 text-xs">
          <label class="flex flex-col gap-1">
            <span class="text-[var(--muted-foreground)]">期望列数</span>
            <input
              v-model.number="expectedColumns"
              type="number"
              min="1"
              class="ot-input h-7 font-mono tabular"
            />
          </label>
          <label class="flex flex-col gap-1">
            <span class="text-[var(--muted-foreground)]">缺列填充值（默认空）</span>
            <input
              v-model="padValue"
              type="text"
              placeholder="留空仅补分隔符"
              class="ot-input h-7"
            />
          </label>
          <label class="flex flex-col gap-1">
            <span class="text-[var(--muted-foreground)]">多列修复策略</span>
            <select v-model="overflowPolicy" class="ot-select h-7">
              <option value="MERGE_LAST">合并多余列至末列</option>
              <option value="TRUNCATE">截断超出列</option>
            </select>
          </label>
          <label class="inline-flex h-7 cursor-pointer items-center gap-1.5 self-end">
            <input v-model="keepHeader" type="checkbox" class="accent-[var(--primary)]" />
            <span>保留首行表头</span>
          </label>
        </div>
      </div>
      <div
        v-if="alignReport"
        class="flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] text-[var(--muted-foreground)] tabular"
      >
        <span>
          补列 {{ alignReport.paddedLines }} · 多列修复 {{ alignReport.overflowFixedLines }} ·
          {{ alignReport.elapsedMs }}ms
        </span>
        <button
          type="button"
          class="cursor-pointer text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          @click="revealInFolder(alignReport.outputPath)"
        >
          定位文件
        </button>
      </div>
    </section>

    <!-- 2. 按列值分组拆分 -->
    <section class="ot-card flex flex-col justify-between gap-2.5 p-3">
      <div>
        <div
          class="mb-2.5 flex items-center justify-between gap-2 border-b border-[var(--border)]/60 pb-2"
        >
          <div class="min-w-0">
            <h2 class="flex items-center gap-1.5 text-[13px] font-semibold tracking-tight">
              <Split class="h-3.5 w-3.5 text-[var(--primary)]" />
              按列值分组拆分
            </h2>
            <p class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
              按租户/机构/渠道列流式拆分成多份文件，自动保留表头
            </p>
          </div>
          <UiButton
            variant="primary"
            size="sm"
            class="shrink-0 whitespace-nowrap"
            :disabled="!filePath || busy"
            @click="runSplitByColumn"
          >
            <Split class="h-3.5 w-3.5" />
            分组拆分
          </UiButton>
        </div>
        <div class="grid grid-cols-2 gap-2 text-xs">
          <label class="flex flex-col gap-1">
            <span class="text-[var(--muted-foreground)]">分组列号（从 1 开始）</span>
            <input
              v-model.number="splitColIndex"
              type="number"
              min="1"
              class="ot-input h-7 font-mono tabular"
            />
          </label>
          <label class="flex flex-col gap-1">
            <span class="text-[var(--muted-foreground)]">输出文件名前缀</span>
            <input v-model="splitColPrefix" type="text" class="ot-input h-7 font-mono" />
          </label>
          <label class="col-span-2 inline-flex h-7 cursor-pointer items-center gap-1.5">
            <input v-model="splitColHasHeader" type="checkbox" class="accent-[var(--primary)]" />
            <span>首行为表头（自动写入每个分组文件首行）</span>
          </label>
        </div>
      </div>
      <div
        v-if="splitColReport"
        class="flex items-center justify-between font-mono text-[11px] tabular"
      >
        <UiBadge tone="success">已拆出 {{ splitColReport.groupCount }} 组</UiBadge>
        <button
          type="button"
          class="cursor-pointer text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
          @click="revealInFolder(splitColReport.outputDir)"
        >
          打开输出目录
        </button>
      </div>
    </section>

    <!-- 3. 定长文件字节宽检测 / 对齐 & 定长↔分隔符互转 -->
    <section class="ot-card col-span-1 flex flex-col gap-2.5 p-3 @3xl:col-span-2">
      <div
        class="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)]/60 pb-2"
      >
        <div class="min-w-0">
          <h2 class="flex items-center gap-1.5 text-[13px] font-semibold tracking-tight">
            <Wrench class="h-3.5 w-3.5 text-[var(--primary)]" />
            定长文件字节宽检测 / 对齐 &amp; 定长↔分隔符互转
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            支持 UTF-8 与 GBK/GB18030 精确字节宽（不切碎中文），左/右补齐与互转
          </p>
        </div>
        <div class="flex items-center gap-2 text-xs">
          <select v-model="fixedEncoding" class="ot-select h-7">
            <option value="GBK">GBK / GB18030（中文 2B）</option>
            <option value="UTF8">UTF-8（中文 3B）</option>
          </select>
          <UiButton variant="secondary" size="sm" @click="addFixedField">
            <Plus class="h-3.5 w-3.5" />
            新增字段
          </UiButton>
        </div>
      </div>

      <div class="overflow-x-auto rounded-lg border border-[var(--border)]">
        <table class="w-full border-collapse text-left text-[12px]">
          <thead class="bg-[var(--muted)]/50 text-[11px] text-[var(--muted-foreground)]">
            <tr>
              <th class="px-2.5 py-1.5 font-medium">字段名</th>
              <th class="px-2.5 py-1.5 font-medium">字节宽</th>
              <th class="px-2.5 py-1.5 font-medium">对齐方向</th>
              <th class="px-2.5 py-1.5 font-medium">填充字符</th>
              <th class="w-10 px-2 py-1.5"></th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="(f, idx) in fixedFields"
              :key="idx"
              class="border-t border-[var(--border)]/60"
            >
              <td class="px-2 py-1">
                <input
                  v-model="f.name"
                  type="text"
                  class="ot-input h-7 w-full font-mono text-[12px]"
                />
              </td>
              <td class="w-28 px-2 py-1">
                <input
                  v-model.number="f.width"
                  type="number"
                  min="1"
                  class="ot-input h-7 w-full font-mono text-[12px] tabular"
                />
              </td>
              <td class="w-40 px-2 py-1.5">
                <select v-model="f.align" class="ot-select h-7 w-full text-[12px]">
                  <option value="LEFT">左对齐 · 右补</option>
                  <option value="RIGHT">右对齐 · 左补</option>
                </select>
              </td>
              <td class="w-24 px-2 py-1.5">
                <input
                  v-model="f.padChar"
                  type="text"
                  maxlength="1"
                  class="ot-input h-7 w-full font-mono text-[12px]"
                />
              </td>
              <td class="px-2 py-1.5 text-right">
                <button
                  type="button"
                  class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--destructive)]"
                  title="删除字段"
                  @click="removeFixedField(idx)"
                >
                  <Trash2 class="h-3.5 w-3.5" />
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div class="flex flex-wrap items-center justify-between gap-2 pt-1 text-[12px]">
        <div class="flex flex-wrap items-center gap-2">
          <UiButton
            variant="secondary"
            size="sm"
            :disabled="!filePath || busy"
            @click="runFixedWidth(false)"
          >
            仅检测定长字节宽
          </UiButton>
          <UiButton
            variant="primary"
            size="sm"
            :disabled="!filePath || busy"
            @click="runFixedWidth(true)"
          >
            检测并输出对齐文件
          </UiButton>
          <label class="flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <input v-model="fixedTruncate" type="checkbox" class="accent-[var(--primary)]" />
            <span>超长安全截断（不切碎汉字）</span>
          </label>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <select v-model="fixedConvertDir" class="ot-select">
            <option value="FIXED_TO_DELIMITED">定长 → 分隔符</option>
            <option value="DELIMITED_TO_FIXED">分隔符 → 定长</option>
          </select>
          <label class="flex items-center gap-1 text-[var(--muted-foreground)]">
            <input v-model="fixedConvertHeader" type="checkbox" class="accent-[var(--primary)]" />
            <span>含表头</span>
          </label>
          <UiButton
            variant="secondary"
            size="sm"
            :disabled="!filePath || busy"
            @click="runFixedConvert"
          >
            执行互转
          </UiButton>
        </div>
      </div>

      <div
        v-if="fixedReport"
        class="ot-tile flex flex-wrap items-center gap-3 px-3 py-2 font-mono text-[11px] tabular"
      >
        <span>期望行宽 {{ fixedReport.expectedLineBytes }}B</span>
        <span>合格 {{ fixedReport.validLines }}</span>
        <span class="text-[var(--warning)]">偏短 {{ fixedReport.shortLines }}</span>
        <span class="text-[var(--destructive)]">偏长 {{ fixedReport.longLines }}</span>
        <span v-if="fixedReport.outputPath" class="text-[var(--success)]">
          已修复 {{ fixedReport.fixedLines }} 行
        </span>
      </div>
    </section>
  </div>
</template>
