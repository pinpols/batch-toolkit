<script setup lang="ts">
import { ref } from 'vue'
import { BarChart3, Download, FileCode2, FolderOpen, FolderSearch, Play } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { formatBytes, formatDuration } from '@/lib/format'
import {
  createTaskId,
  inferSchema,
  inspectDirectory,
  pickLocalDirectory,
  pickLocalFile,
  pickSavePath,
  profileFile,
  readTextFile,
  validateSchema,
  writeTextFile,
} from '@/lib/ipc'
import type {
  DirectoryInspectReport,
  FileProfileReport,
  OttokSchemaContract,
  SchemaValidateReport,
  TaskProgress,
} from '@/types/toolkit'

const props = defineProps<{
  tab: 'schema' | 'profile' | 'directory'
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

// 1. Schema 与尾标契约
const schemaJson = ref('')
const trailerEnabled = ref(false)
const trailerCountCol = ref('1')
const trailerAmountCol = ref('2')
const schemaReport = ref<SchemaValidateReport | null>(null)

// 2. 列级数据画像
const profileTopK = ref(5)
const profileReport = ref<FileProfileReport | null>(null)

// 3. 目录批量巡检
const dirReport = ref<DirectoryInspectReport | null>(null)

async function handleInferSchema() {
  if (!props.filePath) return
  try {
    const contract = await inferSchema(props.filePath, props.delimiter || ',', true)
    schemaJson.value = JSON.stringify(contract, null, 2)
    emit('notify', 'info', `已从表头推导 ${contract.columnRules.length} 列 Schema 模板`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function handleImportSchema() {
  const selected = await pickLocalFile()
  if (!selected) return
  try {
    schemaJson.value = await readTextFile(selected)
    emit('notify', 'info', `已加载契约文件：${selected}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function handleExportSchema() {
  if (!schemaJson.value.trim()) return
  const target = await pickSavePath('contract.ottok-schema.json')
  if (!target) return
  try {
    await writeTextFile(target, schemaJson.value)
    emit('notify', 'info', `Schema 契约已导出至：${target}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function runSchemaValidate() {
  if (!props.filePath || props.busy || !schemaJson.value.trim()) return
  let parsed: OttokSchemaContract
  try {
    parsed = JSON.parse(schemaJson.value) as OttokSchemaContract
  } catch (e) {
    emit('notify', 'error', `Schema JSON 解析失败：${String(e)}`)
    return
  }
  if (trailerEnabled.value) {
    parsed.trailer = {
      enabled: true,
      delimiter: parsed.delimiter || ',',
      countColumn: trailerCountCol.value.trim() ? Number(trailerCountCol.value) : null,
      amountColumn: trailerAmountCol.value.trim() ? Number(trailerAmountCol.value) : null,
    }
  }
  const taskId = createTaskId('schema')
  emit('taskStart', taskId, `正在按契约 ${parsed.name} 校验文件…`)
  try {
    schemaReport.value = await validateSchema(taskId, props.filePath, parsed, (p) =>
      emit('taskProgress', p),
    )
    emit(
      'notify',
      schemaReport.value.rulesReport.passed ? 'info' : 'error',
      schemaReport.value.rulesReport.passed
        ? `Schema 契约校验通过（${schemaReport.value.rulesReport.dataRecords.toLocaleString()} 条）`
        : `Schema 校验发现 ${schemaReport.value.rulesReport.violationCount} 处违规`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runProfile() {
  if (!props.filePath || props.busy) return
  const taskId = createTaskId('profile')
  emit('taskStart', taskId, '正在流式生成列级数据画像…')
  try {
    profileReport.value = await profileFile(
      taskId,
      props.filePath,
      {
        delimiter: props.delimiter || ',',
        csvQuoted: true,
        hasHeader: true,
        topK: Math.max(1, Math.min(20, Number(profileTopK.value) || 5)),
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `画像完成：${profileReport.value.columnCount} 列 / ${profileReport.value.totalRows.toLocaleString()} 行`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runDirInspect() {
  if (props.busy) return
  const dir = await pickLocalDirectory()
  if (!dir) return
  const taskId = createTaskId('dir-inspect')
  emit('taskStart', taskId, '正在批量巡检目录下全部数据文件…')
  try {
    dirReport.value = await inspectDirectory(taskId, dir, (p) => emit('taskProgress', p))
    emit(
      'notify',
      dirReport.value.unhealthyFiles === 0 ? 'info' : 'error',
      `目录巡检完成：共 ${dirReport.value.totalFiles} 个文件，健康 ${dirReport.value.healthyFiles}，异常 ${dirReport.value.unhealthyFiles}`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function exportDirMarkdown() {
  if (!dirReport.value) return
  const target = await pickSavePath('directory-health-report.md')
  if (!target) return
  const lines = [
    `# OttoK 目录批量体检报告`,
    ``,
    `- 目录：\`${dirReport.value.directory}\``,
    `- 文件总数：${dirReport.value.totalFiles}（健康 ${dirReport.value.healthyFiles} / 异常 ${dirReport.value.unhealthyFiles}）`,
    `- 总体积：${formatBytes(dirReport.value.totalBytes)} · 总行数：${dirReport.value.totalLines.toLocaleString()}`,
    ``,
    `| 文件名 | 大小 | 行数 | 换行 | 状态 | 非法 UTF-8 | 错列/定长 |`,
    `| --- | ---: | ---: | --- | --- | ---: | ---: |`,
    ...dirReport.value.items.map(
      (i) =>
        `| ${i.fileName} | ${formatBytes(i.byteSize)} | ${i.lineCount} | ${i.lineEnding} | ${i.healthy ? '健康' : '异常'} | ${i.invalidUtf8Lines} | ${i.formatMismatchLines} |`,
    ),
  ]
  try {
    await writeTextFile(target, lines.join('\n'))
    emit('notify', 'info', `目录体检报告已导出至：${target}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}
</script>

<template>
  <!-- 1. Schema 与尾标契约 -->
  <div v-if="tab === 'schema'" class="flex flex-col gap-4">
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div
        class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
      >
        <div>
          <div class="flex items-center gap-2">
            <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              离线 Schema 契约与尾标自动核对
            </h2>
            <UiBadge tone="primary">ottok-schema-v1</UiBadge>
          </div>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            导入/推导 .ottok-schema.json 规则模板，一键全字段校验并支持从尾行自动提取笔数与总金额
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <UiButton size="sm" :disabled="!filePath" @click="handleInferSchema">
            <FileCode2 class="h-3.5 w-3.5" /> 从表头推导
          </UiButton>
          <UiButton size="sm" @click="handleImportSchema">
            <FolderOpen class="h-3.5 w-3.5" /> 导入 JSON
          </UiButton>
          <UiButton size="sm" :disabled="!schemaJson.trim()" @click="handleExportSchema">
            <Download class="h-3.5 w-3.5" /> 导出 JSON
          </UiButton>
          <UiButton
            variant="primary"
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath || !schemaJson.trim()"
            @click="runSchemaValidate"
          >
            <Play class="h-3.5 w-3.5" /> 执行校验
          </UiButton>
        </div>
      </div>

      <div class="mb-3 flex flex-wrap items-center gap-3 text-xs">
        <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
          <input v-model="trailerEnabled" type="checkbox" class="accent-[var(--primary)]" />
          <span>自动从尾行提取笔数与总金额（Trailer）</span>
        </label>
        <template v-if="trailerEnabled">
          <label class="inline-flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <span>笔数列</span>
            <input v-model="trailerCountCol" class="ot-input w-16 tabular" />
          </label>
          <label class="inline-flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <span>金额列</span>
            <input v-model="trailerAmountCol" class="ot-input w-16 tabular" />
          </label>
        </template>
      </div>

      <textarea
        v-model="schemaJson"
        rows="8"
        class="w-full rounded-lg border border-[var(--border)] bg-[var(--canvas)]/70 p-3 font-mono text-xs text-[var(--foreground)] focus-visible:border-[var(--primary)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/30"
        placeholder='点击"从表头推导"或"导入 JSON"加载 .ottok-schema.json 规则契约…'
      />
    </section>

    <section
      v-if="schemaReport"
      class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div class="flex flex-wrap items-center gap-2 text-xs">
        <UiBadge :tone="schemaReport.rulesReport.passed ? 'success' : 'destructive'">
          {{ schemaReport.rulesReport.passed ? '契约校验通过' : '存在违规项' }}
        </UiBadge>
        <span class="font-mono tabular text-[var(--muted-foreground)]">
          明细 {{ schemaReport.rulesReport.dataRecords.toLocaleString() }} 条 · 违规
          {{ schemaReport.rulesReport.violationCount }} 处
        </span>
        <span v-if="schemaReport.extractedTrailerCount != null" class="font-mono tabular">
          尾标笔数 {{ schemaReport.extractedTrailerCount }}
        </span>
        <span v-if="schemaReport.extractedTrailerAmount" class="font-mono tabular">
          尾标金额 {{ schemaReport.extractedTrailerAmount }}
        </span>
      </div>
    </section>
  </div>

  <!-- 2. 列级数据画像 -->
  <div v-else-if="tab === 'profile'" class="flex flex-col gap-4">
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div
        class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
      >
        <div>
          <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
            单趟流式列级数据画像（Data Profiling）
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            统计每列空值率、字节长度范围、数值 Min/Max/Sum 与高频枚举 Top-K（恒定低内存有界跟踪）
          </p>
        </div>
        <div class="flex items-center gap-2">
          <label class="inline-flex items-center gap-1.5 text-xs text-[var(--muted-foreground)]">
            <span>Top-K</span>
            <input
              v-model.number="profileTopK"
              type="number"
              min="1"
              max="20"
              class="ot-input w-16 tabular"
            />
          </label>
          <UiButton
            variant="primary"
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runProfile"
          >
            <BarChart3 class="h-3.5 w-3.5" /> 生成画像
          </UiButton>
        </div>
      </div>

      <div v-if="profileReport" class="overflow-x-auto">
        <div class="mb-2 font-mono text-[11px] tabular text-[var(--muted-foreground)]">
          已分析 {{ profileReport.totalRows.toLocaleString() }} 行 ·
          {{ profileReport.columnCount }} 列 · 耗时 {{ formatDuration(profileReport.elapsedMs) }}
        </div>
        <table class="w-full border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border)] text-[var(--muted-foreground)]">
              <th class="py-2 pr-3 font-medium">列</th>
              <th class="py-2 pr-3 font-medium">空值率</th>
              <th class="py-2 pr-3 font-medium">字节长</th>
              <th class="py-2 pr-3 font-medium">数值范围 / 合计</th>
              <th class="py-2 font-medium">高频 Top-K</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="col in profileReport.columns"
              :key="col.columnIndex"
              class="border-b border-[var(--border)]/60"
            >
              <td class="whitespace-nowrap py-2 pr-3 font-mono font-medium">
                #{{ col.columnIndex }} {{ col.name }}
              </td>
              <td class="whitespace-nowrap py-2 pr-3 font-mono tabular">
                <UiBadge :tone="col.emptyRate > 0 ? 'warning' : 'success'">
                  {{ col.emptyRate }}% ({{ col.emptyCount }})
                </UiBadge>
              </td>
              <td class="whitespace-nowrap py-2 pr-3 font-mono tabular">
                {{ col.minByteLen }} ~ {{ col.maxByteLen }} B
              </td>
              <td
                class="whitespace-nowrap py-2 pr-3 font-mono tabular text-[var(--muted-foreground)]"
              >
                <template v-if="col.numericSum">
                  {{ col.numericMin }} ~ {{ col.numericMax }} (Σ {{ col.numericSum }})
                </template>
                <template v-else>-</template>
              </td>
              <td class="py-2">
                <div class="flex flex-wrap gap-1">
                  <UiBadge v-for="tv in col.topValues" :key="tv.value" tone="neutral">
                    {{ tv.value }} ×{{ tv.count }}
                  </UiBadge>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>

  <!-- 3. 目录批量巡检 -->
  <div v-else class="flex flex-col gap-4">
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div
        class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
      >
        <div>
          <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
            目录级批量体检与汇总报告
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            一键流式巡检目录下全部数据文件（自动跳过 .chk），输出汇总健康度并导出 Markdown 报告
          </p>
        </div>
        <div class="flex gap-2">
          <UiButton
            variant="primary"
            size="sm"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy"
            @click="runDirInspect"
          >
            <FolderSearch class="h-3.5 w-3.5" /> 选择目录
          </UiButton>
          <UiButton v-if="dirReport" size="sm" @click="exportDirMarkdown">
            <Download class="h-3.5 w-3.5" /> 导出 MD
          </UiButton>
        </div>
      </div>

      <div v-if="dirReport" class="flex flex-col gap-3">
        <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <div class="ot-tile">
            <div class="text-[11px] text-[var(--muted-foreground)]">文件总数</div>
            <div class="mt-1 font-mono text-base font-semibold tabular">
              {{ dirReport.totalFiles }}
            </div>
          </div>
          <div class="ot-tile">
            <div class="text-[11px] text-[var(--muted-foreground)]">健康文件</div>
            <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--success)]">
              {{ dirReport.healthyFiles }}
            </div>
          </div>
          <div class="ot-tile">
            <div class="text-[11px] text-[var(--muted-foreground)]">异常文件</div>
            <div
              class="mt-1 font-mono text-base font-semibold tabular"
              :class="{ 'text-[var(--destructive)]': dirReport.unhealthyFiles > 0 }"
            >
              {{ dirReport.unhealthyFiles }}
            </div>
          </div>
          <div class="ot-tile">
            <div class="text-[11px] text-[var(--muted-foreground)]">总体积 / 总行数</div>
            <div class="mt-1 font-mono text-sm font-semibold tabular">
              {{ formatBytes(dirReport.totalBytes) }} · {{ dirReport.totalLines.toLocaleString() }}
            </div>
          </div>
        </div>

        <div class="overflow-x-auto">
          <table class="w-full border-collapse text-left text-xs">
            <thead>
              <tr class="border-b border-[var(--border)] text-[var(--muted-foreground)]">
                <th class="py-2 pr-3 font-medium">文件名</th>
                <th class="py-2 pr-3 font-medium">大小</th>
                <th class="py-2 pr-3 font-medium">行数</th>
                <th class="py-2 pr-3 font-medium">换行</th>
                <th class="py-2 font-medium">状态</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="item in dirReport.items"
                :key="item.filePath"
                class="border-b border-[var(--border)]/60"
              >
                <td class="py-1.5 pr-3 font-mono">{{ item.fileName }}</td>
                <td class="py-1.5 pr-3 font-mono tabular">{{ formatBytes(item.byteSize) }}</td>
                <td class="py-1.5 pr-3 font-mono tabular">{{ item.lineCount.toLocaleString() }}</td>
                <td class="py-1.5 pr-3 font-mono">{{ item.lineEnding }}</td>
                <td class="py-1.5">
                  <UiBadge :tone="item.healthy ? 'success' : 'destructive'">
                    {{
                      item.healthy
                        ? '健康'
                        : `异常 (${item.invalidUtf8Lines + item.formatMismatchLines})`
                    }}
                  </UiBadge>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </section>
  </div>
</template>
