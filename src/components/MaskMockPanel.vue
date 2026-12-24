<script setup lang="ts">
import { ref } from 'vue'
import { Shield, Sparkles } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, generateMockFile, maskFile, pickSavePath } from '@/lib/ipc'
import type {
  MaskReport,
  MaskStrategy,
  MockFormat,
  MockGenerateReport,
  TaskProgress,
} from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  delimiter: string
  busy: boolean
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string]
  taskProgress: [progress: TaskProgress]
  taskEnd: []
  notify: [kind: 'info' | 'error', message: string]
}>()

// 离线脱敏参数
const maskColumnIndex = ref(2)
const maskStrategy = ref<MaskStrategy>('BANK_CARD')
const maskGenChk = ref(true)
const maskReport = ref<MaskReport | null>(null)

// 仿真造数参数
const mockFormat = ref<MockFormat>('CSV')
const mockRows = ref(100000)
const mockBadEvery = ref(0)
const mockGenChk = ref(true)
const mockReport = ref<MockGenerateReport | null>(null)

async function runMask() {
  if (!props.filePath || props.busy) return
  const out = await pickSavePath(deriveSiblingPath(props.filePath, 'masked'))
  if (!out) return
  const taskId = createTaskId('mask')
  emit('taskStart', taskId, '正在流式执行敏感列离线脱敏…')
  try {
    maskReport.value = await maskFile(
      taskId,
      props.filePath,
      {
        outputPath: out,
        delimiter: props.delimiter ? props.delimiter[0] : ',',
        csvQuoted: true,
        hasHeader: true,
        rules: [{ columnIndex: Math.max(0, maskColumnIndex.value), strategy: maskStrategy.value }],
        generateChk: maskGenChk.value,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `脱敏完成：已脱敏 ${maskReport.value.maskedCells.toLocaleString()} 个单元格 → ${maskReport.value.outputPath}`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runMock() {
  if (props.busy) return
  const defaultName = mockFormat.value === 'CSV' ? 'mock_orders.csv' : 'mock_orders.dat'
  const out = await pickSavePath(defaultName)
  if (!out) return
  const taskId = createTaskId('mock')
  emit('taskStart', taskId, `正在流式生成 ${mockRows.value.toLocaleString()} 行仿真大文件…`)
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
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `仿真文件已生成：${formatBytes(mockReport.value.byteSize)}（共 ${mockReport.value.totalLines.toLocaleString()} 行）`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="mb-2 flex items-center justify-between">
        <h2 class="text-xs font-semibold">离线敏感字段脱敏（数据不出本机）</h2>
        <UiButton variant="primary" size="sm" :disabled="busy || !filePath" @click="runMask">
          <Shield class="h-3.5 w-3.5" /> 选择输出并脱敏
        </UiButton>
      </div>
      <div class="mt-2 flex flex-wrap items-center gap-3 text-xs">
        <label class="inline-flex items-center gap-1.5">
          <span class="text-[var(--muted-foreground)]">列索引（0 起）</span>
          <input
            v-model.number="maskColumnIndex"
            type="number"
            min="0"
            class="w-20 rounded-lg border border-[var(--border)] bg-transparent px-2 py-1 font-mono text-xs tabular"
          />
        </label>
        <label class="inline-flex items-center gap-1.5">
          <span class="text-[var(--muted-foreground)]">策略</span>
          <select
            v-model="maskStrategy"
            class="rounded-lg border border-[var(--border)] bg-[var(--card)] px-2 py-1 font-mono text-xs"
          >
            <option value="BANK_CARD">银行卡 (BANK_CARD)</option>
            <option value="PHONE">手机号 (PHONE)</option>
            <option value="ID_CARD">身份证 (ID_CARD)</option>
            <option value="NAME">姓名 (NAME)</option>
            <option value="EMAIL">邮箱 (EMAIL)</option>
            <option value="HASH_SHA256">SHA-256 哈希</option>
            <option value="REDACT">全遮蔽 (***)</option>
          </select>
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1.5">
          <input v-model="maskGenChk" type="checkbox" class="accent-[var(--primary)]" />
          <span>生成 .chk</span>
        </label>
      </div>
      <div v-if="maskReport" class="mt-3 flex flex-wrap gap-2 text-xs">
        <UiBadge tone="success">脱敏 {{ maskReport.maskedCells.toLocaleString() }} 处</UiBadge>
        <span class="truncate font-mono text-[11px] text-[var(--muted-foreground)]">
          {{ maskReport.outputPath }}
        </span>
      </div>
    </section>

    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="mb-2 flex items-center justify-between">
        <h2 class="text-xs font-semibold">仿真大文件造数 & 坏行注入</h2>
        <UiButton variant="primary" size="sm" :disabled="busy" @click="runMock">
          <Sparkles class="h-3.5 w-3.5" /> 生成测试文件
        </UiButton>
      </div>
      <div class="mt-2 flex flex-wrap items-center gap-3 text-xs">
        <label class="inline-flex items-center gap-1.5">
          <span class="text-[var(--muted-foreground)]">格式</span>
          <select
            v-model="mockFormat"
            class="rounded-lg border border-[var(--border)] bg-[var(--card)] px-2 py-1 font-mono text-xs"
          >
            <option value="CSV">CSV</option>
            <option value="FIXED_WIDTH">定长 (48B)</option>
          </select>
        </label>
        <label class="inline-flex items-center gap-1.5">
          <span class="text-[var(--muted-foreground)]">行数</span>
          <input
            v-model.number="mockRows"
            type="number"
            min="1"
            class="w-28 rounded-lg border border-[var(--border)] bg-transparent px-2 py-1 font-mono text-xs tabular"
          />
        </label>
        <label class="inline-flex items-center gap-1.5">
          <span class="text-[var(--muted-foreground)]">每 N 行注入坏行</span>
          <input
            v-model.number="mockBadEvery"
            type="number"
            min="0"
            class="w-20 rounded-lg border border-[var(--border)] bg-transparent px-2 py-1 font-mono text-xs tabular"
          />
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1.5">
          <input v-model="mockGenChk" type="checkbox" class="accent-[var(--primary)]" />
          <span>附带 .chk</span>
        </label>
      </div>
      <div v-if="mockReport" class="mt-3 flex flex-wrap gap-2 text-xs">
        <UiBadge tone="success">{{ formatBytes(mockReport.byteSize) }}</UiBadge>
        <UiBadge v-if="mockReport.injectedBadLines > 0" tone="warning">
          注入坏行 {{ mockReport.injectedBadLines }}
        </UiBadge>
      </div>
    </section>
  </div>
</template>
