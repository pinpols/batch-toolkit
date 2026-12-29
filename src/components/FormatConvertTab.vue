<script setup lang="ts">
import { ref, watch } from 'vue'
import { ArrowLeftRight, Binary, Braces, Eye, Plus, Trash2 } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import { createTaskId, pickSavePath, revealInFolder } from '@/lib/ipc'
import { convertBinFixed, csvToJson, jsonToCsv, previewHexDump } from '@/lib/ipcOps'
import type {
  BinFixedConvertReport,
  BinFixedDirection,
  ByteWidthEncoding,
  CsvToJsonReport,
  FixedFieldSpec,
  HexDumpReport,
  JsonToCsvReport,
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

// 1. JSON / JSONL ↔ CSV
const jsonFlatten = ref(true)
const jsonWriteHeader = ref(true)
const csvHasHeader = ref(true)
const csvOutputArray = ref(false)
const csvInferTypes = ref(true)
const jsonToCsvReport = ref<JsonToCsvReport | null>(null)
const csvToJsonReport = ref<CsvToJsonReport | null>(null)

// 2. 无换行纯定长 .bin/.dat ↔ 分隔符 + Hex 预览
const binDirection = ref<BinFixedDirection>('BIN_TO_DELIMITED')
const binEncoding = ref<ByteWidthEncoding>('GBK')
const binHasHeader = ref(true)
const binFields = ref<FixedFieldSpec[]>([
  { name: 'acct_no', width: 16, align: 'LEFT', padChar: ' ' },
  { name: 'cust_name', width: 12, align: 'LEFT', padChar: ' ' },
  { name: 'amount', width: 12, align: 'RIGHT', padChar: '0' },
])
const binReport = ref<BinFixedConvertReport | null>(null)

const hexOffset = ref(0)
const hexReport = ref<HexDumpReport | null>(null)
const hexLoading = ref(false)
let fileEpoch = 0
let hexRequestSeq = 0

watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  () => {
    fileEpoch += 1
    hexRequestSeq += 1
    jsonToCsvReport.value = null
    csvToJsonReport.value = null
    binReport.value = null
    hexReport.value = null
    hexOffset.value = 0
    hexLoading.value = false
  },
)

function addBinField() {
  binFields.value.push({
    name: `col_${binFields.value.length + 1}`,
    width: 10,
    align: 'LEFT',
    padChar: ' ',
  })
}

function removeBinField(idx: number) {
  if (binFields.value.length > 1) {
    binFields.value.splice(idx, 1)
  }
}

function sanitizedBinFields(): FixedFieldSpec[] {
  return binFields.value.map((f) => ({
    ...f,
    name: f.name.trim() || 'col',
    width: Math.max(1, Math.floor(f.width || 1)),
    padChar: f.padChar && f.padChar.length > 0 ? f.padChar.charAt(0) : ' ',
  }))
}

async function runJsonToCsv() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const epoch = fileEpoch
  const out = await pickSavePath(`${deriveSiblingPath(targetPath, 'from_json')}.csv`)
  if (!out || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  jsonToCsvReport.value = null
  const taskId = createTaskId('json2csv')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式转换 JSON/JSONL → CSV…', targetPath)
  try {
    const res = await jsonToCsv(
      taskId,
      targetPath,
      out,
      {
        delimiter: props.delimiter || ',',
        flattenNested: jsonFlatten.value,
        writeHeader: jsonWriteHeader.value,
        inferRows: 2000,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `转换完成（${res.detectedFormat} → CSV）：写入 ${res.writtenRows} 行，${res.columns.length} 列`
    outcome = { status: 'success', summary: msg, outputPath: res.outputPath }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    jsonToCsvReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runCsvToJson() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const epoch = fileEpoch
  const ext = csvOutputArray.value ? 'json' : 'jsonl'
  const out = await pickSavePath(`${deriveSiblingPath(targetPath, 'from_csv')}.${ext}`)
  if (!out || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  csvToJsonReport.value = null
  const taskId = createTaskId('csv2json')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, `正在流式转换 CSV → ${ext.toUpperCase()}…`, targetPath)
  try {
    const res = await csvToJson(
      taskId,
      targetPath,
      out,
      {
        delimiter: props.delimiter || ',',
        csvQuoted: true,
        hasHeader: csvHasHeader.value,
        outputArray: csvOutputArray.value,
        inferTypes: csvInferTypes.value,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `转换完成（CSV → ${res.outputFormat}）：写入 ${res.writtenRecords} 条记录`
    outcome = { status: 'success', summary: msg, outputPath: res.outputPath }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    csvToJsonReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runBinConvert() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const epoch = fileEpoch
  const suffix = binDirection.value === 'BIN_TO_DELIMITED' ? 'from_bin.csv' : 'fixed.bin'
  const out = await pickSavePath(`${deriveSiblingPath(targetPath, suffix)}`)
  if (!out || props.busy || epoch !== fileEpoch || props.filePath !== targetPath) return
  binReport.value = null
  const taskId = createTaskId('bin_convert')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式执行无换行 .bin 定长与分隔符互转…', targetPath)
  try {
    const res = await convertBinFixed(
      taskId,
      targetPath,
      out,
      {
        direction: binDirection.value,
        fields: sanitizedBinFields(),
        delimiter: props.delimiter || ',',
        encoding: binEncoding.value,
        csvQuoted: true,
        hasHeader: binHasHeader.value,
        trimPadding: true,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `互转完成（每条 ${res.recordByteWidth}B）：处理 ${res.processedRecords} 条记录${res.trailingPartialBytes > 0 ? `，尾部余留 ${res.trailingPartialBytes}B` : ''}`
    outcome = { status: 'success', summary: msg, outputPath: res.outputPath }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    binReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runHexPreview(targetOffset?: number) {
  const targetPath = props.filePath
  if (!targetPath || hexLoading.value) return
  if (targetOffset !== undefined) {
    hexOffset.value = Math.max(0, targetOffset)
  }
  const seq = ++hexRequestSeq
  hexLoading.value = true
  try {
    const res = await previewHexDump(targetPath, Math.max(0, hexOffset.value), 256)
    if (seq !== hexRequestSeq || props.filePath !== targetPath) return
    hexReport.value = res
  } catch (e) {
    if (seq !== hexRequestSeq || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    if (seq === hexRequestSeq) {
      hexLoading.value = false
    }
  }
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
    <!-- 1. JSON / JSONL ↔ CSV 互转 -->
    <section class="ot-card col-span-1 flex flex-col gap-3 p-4 lg:col-span-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Braces class="h-4 w-4 text-[var(--primary)]" />
          <h3 class="text-[13px] font-semibold">JSON / JSONL ↔ CSV 流式互转</h3>
        </div>
        <UiBadge tone="primary">嵌套扁平化 · O(单行) 内存</UiBadge>
      </div>

      <div class="grid grid-cols-1 gap-3 @xl:grid-cols-2 text-[12px]">
        <!-- JSON -> CSV -->
        <div class="ot-tile flex flex-col gap-2.5">
          <div class="font-medium text-[var(--foreground)]">JSON / JSONL → CSV</div>
          <p class="text-[11px] text-[var(--muted-foreground)]">
            自动识别 JSONL 或 JSON 数组，支持嵌套对象按点号（a.b）扁平化并自动推断列头。
          </p>
          <div class="flex flex-wrap items-center gap-3">
            <label class="flex items-center gap-1.5">
              <input v-model="jsonFlatten" type="checkbox" class="accent-[var(--primary)]" />
              <span>嵌套对象扁平化</span>
            </label>
            <label class="flex items-center gap-1.5">
              <input v-model="jsonWriteHeader" type="checkbox" class="accent-[var(--primary)]" />
              <span>输出表头</span>
            </label>
          </div>
          <div class="flex items-center justify-between gap-2 pt-1">
            <UiButton
              variant="primary"
              size="sm"
              :disabled="!filePath || busy"
              @click="runJsonToCsv"
            >
              <ArrowLeftRight class="h-3.5 w-3.5" />
              转为 CSV
            </UiButton>
            <button
              v-if="jsonToCsvReport"
              type="button"
              class="cursor-pointer font-mono text-[11px] text-[var(--primary)] hover:underline tabular"
              @click="revealInFolder(jsonToCsvReport.outputPath)"
            >
              {{ jsonToCsvReport.writtenRows }} 行 · {{ jsonToCsvReport.columns.length }} 列（定位）
            </button>
          </div>
        </div>

        <!-- CSV -> JSON -->
        <div class="ot-tile flex flex-col gap-2.5">
          <div class="font-medium text-[var(--foreground)]">CSV / 分隔符 → JSONL / JSON 数组</div>
          <p class="text-[11px] text-[var(--muted-foreground)]">
            按当前分隔符流式导出 JSONL（大文件推荐）或 JSON 数组，保留带前导零编号为字符串。
          </p>
          <div class="flex flex-wrap items-center gap-3">
            <label class="flex items-center gap-1.5">
              <input v-model="csvHasHeader" type="checkbox" class="accent-[var(--primary)]" />
              <span>首行为字段名</span>
            </label>
            <label class="flex items-center gap-1.5">
              <input v-model="csvInferTypes" type="checkbox" class="accent-[var(--primary)]" />
              <span>推断数字/布尔</span>
            </label>
            <label class="flex items-center gap-1.5">
              <input v-model="csvOutputArray" type="checkbox" class="accent-[var(--primary)]" />
              <span>输出 JSON 数组</span>
            </label>
          </div>
          <div class="flex items-center justify-between gap-2 pt-1">
            <UiButton
              variant="primary"
              size="sm"
              :disabled="!filePath || busy"
              @click="runCsvToJson"
            >
              <ArrowLeftRight class="h-3.5 w-3.5" />
              转为 {{ csvOutputArray ? 'JSON 数组' : 'JSONL' }}
            </UiButton>
            <button
              v-if="csvToJsonReport"
              type="button"
              class="cursor-pointer font-mono text-[11px] text-[var(--primary)] hover:underline tabular"
              @click="revealInFolder(csvToJsonReport.outputPath)"
            >
              {{ csvToJsonReport.writtenRecords }} 条（定位）
            </button>
          </div>
        </div>
      </div>
    </section>

    <!-- 2. 无换行纯定长 .bin/.dat ↔ 分隔符互转 + 十六进制 Hex 预览 -->
    <section class="ot-card col-span-1 flex flex-col gap-3 p-4 lg:col-span-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Binary class="h-4 w-4 text-[var(--primary)]" />
          <h3 class="text-[13px] font-semibold">
            无换行纯定长 .bin/.dat 互转 &amp; 十六进制 Hex 预览
          </h3>
        </div>
        <div class="flex items-center gap-2 text-xs">
          <select v-model="binEncoding" class="ot-select h-7">
            <option value="GBK">GBK / GB18030（中文 2B）</option>
            <option value="UTF8">UTF-8（中文 3B）</option>
          </select>
          <UiButton variant="secondary" size="sm" @click="addBinField">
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
            <tr v-for="(f, idx) in binFields" :key="idx" class="border-t border-[var(--border)]/60">
              <td class="px-2 py-1.5">
                <input
                  v-model="f.name"
                  type="text"
                  class="ot-input h-7 w-full font-mono text-[12px]"
                />
              </td>
              <td class="w-28 px-2 py-1.5">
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
                  @click="removeBinField(idx)"
                >
                  <Trash2 class="h-3.5 w-3.5" />
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div class="flex flex-wrap items-center gap-2">
          <select v-model="binDirection" class="ot-select h-7">
            <option value="BIN_TO_DELIMITED">无换行 .bin/.dat → 分隔符 CSV</option>
            <option value="DELIMITED_TO_BIN">分隔符 CSV → 无换行 .bin/.dat</option>
          </select>
          <label
            class="inline-flex h-8 cursor-pointer items-center gap-1.5 text-[var(--muted-foreground)]"
          >
            <input v-model="binHasHeader" type="checkbox" class="accent-[var(--primary)]" />
            <span>含表头</span>
          </label>
          <UiButton
            variant="primary"
            size="sm"
            :disabled="!filePath || busy"
            @click="runBinConvert"
          >
            执行 .bin 互转
          </UiButton>
        </div>

        <div class="flex flex-wrap items-center gap-1.5">
          <label class="flex items-center gap-1 text-[var(--muted-foreground)]">
            <span>偏移(B)</span>
            <input
              v-model.number="hexOffset"
              type="number"
              min="0"
              step="256"
              class="ot-input h-7 w-24 font-mono text-[12px] tabular"
            />
          </label>
          <UiButton
            variant="secondary"
            size="sm"
            :disabled="!filePath || hexLoading"
            @click="runHexPreview()"
          >
            <Eye class="h-3.5 w-3.5" />
            Hex 预览
          </UiButton>
          <UiButton
            v-if="hexReport"
            variant="ghost"
            size="sm"
            :disabled="hexLoading || hexOffset <= 0"
            @click="runHexPreview(hexOffset - 256)"
          >
            -256B
          </UiButton>
          <UiButton
            v-if="hexReport"
            variant="ghost"
            size="sm"
            :disabled="hexLoading || hexOffset + 256 >= hexReport.fileSizeBytes"
            @click="runHexPreview(hexOffset + 256)"
          >
            +256B
          </UiButton>
        </div>
      </div>

      <div
        v-if="binReport"
        class="ot-tile flex flex-wrap items-center justify-between gap-2 px-3 py-2 font-mono text-[11px] tabular"
      >
        <span>
          单条 {{ binReport.recordByteWidth }}B · 处理 {{ binReport.processedRecords }} 条 · 耗时
          {{ binReport.elapsedMs }}ms
        </span>
        <button
          type="button"
          class="cursor-pointer text-[var(--primary)] hover:underline"
          @click="revealInFolder(binReport.outputPath)"
        >
          定位输出文件
        </button>
      </div>

      <div v-if="hexReport" class="ot-tile flex flex-col gap-2">
        <div
          class="flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] text-[var(--muted-foreground)] tabular"
        >
          <span>魔数识别：{{ hexReport.magicHint }}</span>
          <span>
            总大小 {{ formatBytes(hexReport.fileSizeBytes) }} · 展示偏移
            {{ hexReport.startOffset }} 起 {{ hexReport.bytesRead }}B
          </span>
        </div>
        <div
          class="max-h-56 overflow-auto rounded-md bg-[var(--background)] p-2.5 font-mono text-[11px] leading-relaxed"
        >
          <div v-for="r in hexReport.rows" :key="r.offset" class="flex gap-4 whitespace-pre">
            <span class="text-[var(--muted-foreground)]">{{ r.offsetHex }}</span>
            <span class="flex-1 text-[var(--foreground)]">{{ r.hexBytes.padEnd(47, ' ') }}</span>
            <span class="text-[var(--primary)]">{{ r.asciiPreview }}</span>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
