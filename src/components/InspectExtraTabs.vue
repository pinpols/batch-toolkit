<script setup lang="ts">
import { ref, watch } from 'vue'
import { BarChart3, Download, FileCode2, FolderOpen, FolderSearch, Play } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { buildBatchConsoleFileTemplate, buildTenantPackageSchemaPreset } from '@/lib/fileTemplate'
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
  TaskOutcome,
  TaskProgress,
} from '@/types/toolkit'

const props = defineProps<{
  tab: 'schema' | 'profile' | 'directory'
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  droppedDir?: string
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string, inputPath?: string | null]
  taskProgress: [taskId: string, progress: TaskProgress]
  taskEnd: [taskId: string, outcome?: TaskOutcome]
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
let fileEpoch = 0
let profileSeq = 0
let dirSeq = 0

watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  () => {
    fileEpoch += 1
    profileSeq += 1
    schemaReport.value = null
    profileReport.value = null
  },
)

async function handleInferSchema() {
  const targetPath = props.filePath
  if (!targetPath) return
  const epoch = fileEpoch
  try {
    const contract = await inferSchema(targetPath, props.delimiter || ',', true)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    schemaJson.value = JSON.stringify(contract, null, 2)
    emit('notify', 'info', `已从表头推导 ${contract.columnRules.length} 列 Schema 模板`)
  } catch (e) {
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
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

function handleLoadTenantPackagePreset() {
  schemaJson.value = JSON.stringify(buildTenantPackageSchemaPreset(), null, 2)
  emit('notify', 'info', '已加载租户配置包上传前自检模板')
}

async function handleExportFileTemplateFromSchema() {
  if (!schemaJson.value.trim()) return
  try {
    const parsed = JSON.parse(schemaJson.value) as OttokSchemaContract
    const draft = buildBatchConsoleFileTemplate(parsed, props.delimiter || ',')
    const target = await pickSavePath(`${draft.templateName}.file-template.json`)
    if (!target) return
    await writeTextFile(target, JSON.stringify(draft, null, 2))
    emit('notify', 'info', `已导出 batch-console FileTemplate 草案：${target}`)
  } catch (e) {
    emit('notify', 'error', `导出模板草案失败：${String(e)}`)
  }
}

async function handleExportFileTemplateFromProfile() {
  if (!profileReport.value) return
  const snapshotEpoch = fileEpoch
  const snapshotSeq = profileSeq
  const draft = buildBatchConsoleFileTemplate(profileReport.value, props.delimiter || ',')
  const target = await pickSavePath(`${draft.templateName}.file-template.json`)
  if (!target || fileEpoch !== snapshotEpoch || profileSeq !== snapshotSeq) return
  try {
    await writeTextFile(target, JSON.stringify(draft, null, 2))
    emit('notify', 'info', `已从列级统计导出 batch-console FileTemplate 草案：${target}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function runSchemaValidate() {
  const targetPath = props.filePath
  if (!targetPath || props.busy || !schemaJson.value.trim()) return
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
  const epoch = fileEpoch
  schemaReport.value = null
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, `正在按契约 ${parsed.name} 校验文件…`, targetPath)
  try {
    const res = await validateSchema(taskId, targetPath, parsed, (p) =>
      emit('taskProgress', taskId, p),
    )
    const msg = res.rulesReport.passed
      ? `Schema 契约校验通过（${res.rulesReport.dataRecords.toLocaleString()} 条）`
      : `Schema 校验发现 ${res.rulesReport.violationCount} 处违规`
    outcome = res.rulesReport.passed
      ? { status: 'success', summary: msg }
      : { status: 'error', message: msg }
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    schemaReport.value = res
    emit('notify', res.rulesReport.passed ? 'info' : 'error', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runProfile() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const taskId = createTaskId('profile')
  const epoch = fileEpoch
  const seq = ++profileSeq
  profileReport.value = null
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式生成列级数据画像…', targetPath)
  try {
    const res = await profileFile(
      taskId,
      targetPath,
      {
        delimiter: props.delimiter || ',',
        csvQuoted: true,
        hasHeader: true,
        topK: Math.max(1, Math.min(20, Number(profileTopK.value) || 5)),
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `画像完成：${res.columnCount} 列 / ${res.totalRows.toLocaleString()} 行`
    outcome = { status: 'success', summary: msg }
    if (epoch !== fileEpoch || seq !== profileSeq || props.filePath !== targetPath) return
    profileReport.value = res
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (epoch !== fileEpoch || seq !== profileSeq || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runDirInspect(overrideDir?: string) {
  if (props.busy) return
  const dir = overrideDir || (await pickLocalDirectory())
  if (!dir || props.busy) return
  const taskId = createTaskId('dir-inspect')
  const seq = ++dirSeq
  dirReport.value = null
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在批量巡检目录下全部数据文件…', dir)
  try {
    const res = await inspectDirectory(taskId, dir, (p) => emit('taskProgress', taskId, p))
    const msg = `目录巡检完成：共 ${res.totalFiles} 个文件，健康 ${res.healthyFiles}，异常 ${res.unhealthyFiles}`
    outcome =
      res.unhealthyFiles === 0
        ? { status: 'success', summary: msg }
        : { status: 'error', message: msg }
    if (seq === dirSeq) {
      dirReport.value = res
      emit('notify', res.unhealthyFiles === 0 ? 'info' : 'error', msg)
    }
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (seq === dirSeq) emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

watch(
  () => props.droppedDir,
  (dir) => {
    if (dir && props.tab === 'directory') void runDirInspect(dir)
  },
  { immediate: true },
)

async function exportDirMarkdown() {
  if (!dirReport.value) return
  const snapshot = dirReport.value
  const snapshotSeq = dirSeq
  const target = await pickSavePath('directory-health-report.md')
  if (!target || dirSeq !== snapshotSeq) return
  const lines = [
    `# OttoK 目录批量体检报告`,
    ``,
    `- 目录：\`${snapshot.directory}\``,
    `- 文件总数：${snapshot.totalFiles}（健康 ${snapshot.healthyFiles} / 异常 ${snapshot.unhealthyFiles}）`,
    `- 总体积：${formatBytes(snapshot.totalBytes)} · 总行数：${snapshot.totalLines.toLocaleString()}`,
    ``,
    `| 文件名 | 大小 | 行数 | 换行 | 状态 | 非法 UTF-8 | 错列/定长 |`,
    `| --- | ---: | ---: | --- | --- | ---: | ---: |`,
    ...snapshot.items.map(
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
              按规则模板核对
            </h2>
            <UiBadge tone="primary">规则模板 v1</UiBadge>
          </div>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            导入或按表头自动生成字段规则，一键检查全文件，并可自动核对末行汇总
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <UiButton size="sm" @click="handleImportSchema">
            <FolderOpen class="h-3.5 w-3.5" /> 导入规则
          </UiButton>
          <UiButton
            variant="primary"
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath || !schemaJson.trim()"
            @click="runSchemaValidate"
          >
            <Play class="h-3.5 w-3.5" /> 开始核对
          </UiButton>
        </div>
      </div>

      <div class="mb-3 flex flex-wrap items-center gap-3 text-xs">
        <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
          <input v-model="trailerEnabled" type="checkbox" class="accent-[var(--primary)]" />
          <span>自动读取文件末行的总笔数与总金额</span>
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
        placeholder='点击"按表头生成"或"导入规则"加载字段核对模板…'
      />

      <div
        class="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)]/50 pt-3 text-xs"
      >
        <div class="flex flex-wrap gap-1.5">
          <UiButton size="sm" variant="ghost" :disabled="!filePath" @click="handleInferSchema">
            <FileCode2 class="h-3.5 w-3.5" /> 按表头生成
          </UiButton>
          <UiButton size="sm" variant="ghost" @click="handleLoadTenantPackagePreset">
            配置包模板
          </UiButton>
        </div>
        <div class="flex flex-wrap gap-1.5">
          <UiButton
            size="sm"
            variant="ghost"
            :disabled="!schemaJson.trim()"
            @click="handleExportSchema"
          >
            <Download class="h-3.5 w-3.5" /> 保存规则
          </UiButton>
          <UiButton
            size="sm"
            variant="ghost"
            :disabled="!schemaJson.trim()"
            @click="handleExportFileTemplateFromSchema"
          >
            导出模板草案
          </UiButton>
        </div>
      </div>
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
            各列数据统计概览
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            快速查看每一列的空值比例、内容长度、数值大小合计以及最常出现的值
          </p>
        </div>
        <div class="flex items-center gap-2">
          <label class="inline-flex items-center gap-1.5 text-xs text-[var(--muted-foreground)]">
            <span>展示前几项</span>
            <input
              v-model.number="profileTopK"
              type="number"
              min="1"
              max="20"
              class="ot-input h-7 w-16 tabular"
            />
          </label>
          <UiButton
            variant="primary"
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runProfile"
          >
            <BarChart3 class="h-3.5 w-3.5" /> 开始统计
          </UiButton>
          <UiButton v-if="profileReport" size="sm" @click="handleExportFileTemplateFromProfile">
            <Download class="h-3.5 w-3.5" /> 导出模板草案
          </UiButton>
        </div>
      </div>

      <div v-if="profileReport" class="overflow-x-auto">
        <div class="mb-2 font-mono text-[11px] tabular text-[var(--muted-foreground)]">
          已统计 {{ profileReport.totalRows.toLocaleString() }} 行 ·
          {{ profileReport.columnCount }} 列 · 耗时 {{ formatDuration(profileReport.elapsedMs) }}
        </div>
        <table class="w-full border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border)] text-[var(--muted-foreground)]">
              <th class="py-2 pr-3 font-medium">列</th>
              <th class="py-2 pr-3 font-medium">空值比例</th>
              <th class="py-2 pr-3 font-medium">内容长度</th>
              <th class="py-2 pr-3 font-medium">数值范围 / 合计</th>
              <th class="py-2 font-medium">常见取值</th>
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
            整目录批量检查
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            一次检查文件夹内所有数据文件（自动跳过 .chk），生成健康度汇总并导出报告
          </p>
        </div>
        <div class="flex gap-2">
          <UiButton
            variant="primary"
            size="sm"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy"
            @click="runDirInspect()"
          >
            <FolderSearch class="h-3.5 w-3.5" /> 选择目录
          </UiButton>
          <UiButton v-if="dirReport" size="sm" @click="exportDirMarkdown">
            <Download class="h-3.5 w-3.5" /> 导出 MD
          </UiButton>
        </div>
      </div>

      <div v-if="dirReport" class="flex flex-col gap-3">
        <div class="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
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
