<script setup lang="ts">
import { ref } from 'vue'
import { Download, FolderOpen, Play, Plus, Trash2, Workflow } from 'lucide-vue-next'

import CronToolsCard from '@/components/CronToolsCard.vue'
import RecipeFlowPreview from '@/components/RecipeFlowPreview.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { formatDuration } from '@/lib/format'
import {
  createTaskId,
  pickLocalDirectory,
  pickLocalFile,
  pickSavePath,
  readTextFile,
  runRecipe,
  writeTextFile,
} from '@/lib/ipc'
import type { OttokRecipe, RecipeRunReport, RecipeStep, TaskProgress } from '@/types/toolkit'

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

const activeSubTab = ref<'recipe' | 'cron'>('recipe')
const activePreset = ref<'clean' | 'gbk' | 'maskSplit' | 'custom'>('clean')
const recipeName = ref('标准入库清洗与出包')

const PRESET_CARDS: Array<{
  id: 'clean' | 'gbk' | 'maskSplit'
  title: string
  desc: string
}> = [
  { id: 'clean', title: '标准清理出包', desc: '统一换行 → 坏行分离 → 生成 .chk' },
  { id: 'gbk', title: '旧编码转 UTF-8', desc: 'GB18030 转码 → 坏行分离 → 生成 .chk' },
  { id: 'maskSplit', title: '脱敏并拆分', desc: '隐私脱敏 → 按行数拆分并附 .chk' },
]
const steps = ref<RecipeStep[]>([
  { kind: 'NORMALIZE', target_line_ending: 'LF', strip_utf8_bom: true },
  { kind: 'CLEAN', delimiter: ',', csv_quoted: true },
  {
    kind: 'GENERATE_CHK',
    schema_version: null,
    biz_date: null,
    batch_no: null,
    file_group_code: null,
    tenant_id: null,
  },
])
const newStepKind = ref<RecipeStep['kind']>('TRANSCODE')
const report = ref<RecipeRunReport | null>(null)

const STEP_LABELS: Record<RecipeStep['kind'], string> = {
  TRANSCODE: '编码转换（自动/GB18030 → UTF-8）',
  NORMALIZE: '清理文件头并统一换行（LF）',
  CLEAN: '分离正常行与异常行（.clean / .bad）',
  MASK: '敏感信息脱敏（姓名 / 手机号）',
  SPLIT: '大文件拆分（每 100,000 行）',
  COMPRESS_GZIP: '压缩为 .gz 文件',
  GENERATE_CHK: '生成 .chk 校验清单（SHA-256）',
}

function applyPreset(kind: 'clean' | 'gbk' | 'maskSplit') {
  activePreset.value = kind
  if (kind === 'clean') {
    recipeName.value = '标准入库清洗与出包'
    steps.value = [
      { kind: 'NORMALIZE', target_line_ending: 'LF', strip_utf8_bom: true },
      { kind: 'CLEAN', delimiter: props.delimiter || ',', csv_quoted: true },
      {
        kind: 'GENERATE_CHK',
        schema_version: null,
        biz_date: null,
        batch_no: null,
        file_group_code: null,
        tenant_id: null,
      },
    ]
  } else if (kind === 'gbk') {
    recipeName.value = '老系统 GB18030 转码入库'
    steps.value = [
      {
        kind: 'TRANSCODE',
        source_encoding: 'GB18030',
        target_line_ending: 'LF',
        strip_utf8_bom: true,
      },
      { kind: 'CLEAN', delimiter: props.delimiter || ',', csv_quoted: true },
      {
        kind: 'GENERATE_CHK',
        schema_version: null,
        biz_date: null,
        batch_no: null,
        file_group_code: null,
        tenant_id: null,
      },
    ]
  } else {
    recipeName.value = '生产样本脱敏与分片外发'
    steps.value = [
      {
        kind: 'MASK',
        delimiter: props.delimiter || ',',
        has_header: true,
        rules: [
          { columnIndex: 2, strategy: 'NAME' },
          { columnIndex: 3, strategy: 'PHONE' },
        ],
      },
      { kind: 'SPLIT', max_lines: 100000, preserve_header: true, generate_chk: true },
    ]
  }
}

function addStep() {
  activePreset.value = 'custom'
  const delim = props.delimiter || ','
  switch (newStepKind.value) {
    case 'TRANSCODE':
      steps.value.push({
        kind: 'TRANSCODE',
        source_encoding: 'AUTO',
        target_line_ending: 'LF',
        strip_utf8_bom: true,
      })
      break
    case 'NORMALIZE':
      steps.value.push({ kind: 'NORMALIZE', target_line_ending: 'LF', strip_utf8_bom: true })
      break
    case 'CLEAN':
      steps.value.push({ kind: 'CLEAN', delimiter: delim, csv_quoted: true })
      break
    case 'MASK':
      steps.value.push({
        kind: 'MASK',
        delimiter: delim,
        has_header: true,
        rules: [{ columnIndex: 2, strategy: 'PHONE' }],
      })
      break
    case 'SPLIT':
      steps.value.push({
        kind: 'SPLIT',
        max_lines: 100000,
        preserve_header: true,
        generate_chk: true,
      })
      break
    case 'COMPRESS_GZIP':
      steps.value.push({ kind: 'COMPRESS_GZIP', generate_chk: true })
      break
    case 'GENERATE_CHK':
      steps.value.push({
        kind: 'GENERATE_CHK',
        schema_version: null,
        biz_date: null,
        batch_no: null,
        file_group_code: null,
        tenant_id: null,
      })
      break
  }
}

function removeStep(idx: number) {
  activePreset.value = 'custom'
  steps.value.splice(idx, 1)
}

function buildRecipe(): OttokRecipe {
  return {
    recipeVersion: 'ottok-recipe-v1',
    name: recipeName.value.trim() || '自定义流水线',
    steps: steps.value,
  }
}

async function importRecipeFile() {
  const selected = await pickLocalFile()
  if (!selected) return
  try {
    const raw = await readTextFile(selected)
    const parsed = JSON.parse(raw) as OttokRecipe
    if (!Array.isArray(parsed.steps)) {
      emit('notify', 'error', 'Recipe JSON 缺少 steps 数组')
      return
    }
    recipeName.value = parsed.name || '已导入流水线'
    steps.value = parsed.steps
    emit('notify', 'info', `已导入流水线配方：${recipeName.value}（${steps.value.length} 步）`)
  } catch (e) {
    emit('notify', 'error', `导入 Recipe 失败：${String(e)}`)
  }
}

async function exportRecipeFile() {
  const target = await pickSavePath('pipeline.ottok-recipe.json')
  if (!target) return
  try {
    await writeTextFile(target, JSON.stringify(buildRecipe(), null, 2))
    emit('notify', 'info', `已导出 Recipe 配方至：${target}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function executeRecipe() {
  if (!props.filePath || props.busy || steps.value.length === 0) return
  const outDir = await pickLocalDirectory()
  if (!outDir) return
  const taskId = createTaskId('recipe')
  emit('taskStart', taskId, `正在执行离线流水线：${recipeName.value}…`)
  try {
    report.value = await runRecipe(taskId, props.filePath, outDir, buildRecipe(), (p) =>
      emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `流水线执行完成（共 ${report.value.stepResults.length} 步，耗时 ${formatDuration(report.value.elapsedMs)}）`,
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
    <div class="inline-flex w-fit items-center gap-1 rounded-lg bg-[var(--muted)] p-0.5 text-xs">
      <button
        v-for="t in [
          { id: 'recipe', label: '自动流程' },
          { id: 'cron', label: '定时推演' },
        ] as const"
        :key="t.id"
        type="button"
        class="cursor-pointer rounded-md px-3 py-1 transition"
        :class="
          activeSubTab === t.id
            ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-xs'
            : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
        "
        @click="activeSubTab = t.id"
      >
        {{ t.label }}
      </button>
    </div>

    <CronToolsCard v-if="activeSubTab === 'cron'" />

    <template v-else>
      <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div
          class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
        >
          <div class="min-w-0">
            <div class="flex items-center gap-2">
              <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                一键多步自动处理
              </h2>
              <UiBadge tone="primary">流程模板 v1</UiBadge>
            </div>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              把转码、清理、脱敏、拆分、压缩和生成 .chk 串成一条流程，保存后可反复使用
            </p>
          </div>
          <div class="flex flex-wrap gap-2">
            <UiButton size="sm" @click="importRecipeFile">
              <FolderOpen class="h-3.5 w-3.5" /> 导入流程
            </UiButton>
            <UiButton size="sm" @click="exportRecipeFile">
              <Download class="h-3.5 w-3.5" /> 保存流程
            </UiButton>
            <UiButton
              variant="primary"
              size="sm"
              class="w-28 shrink-0 whitespace-nowrap"
              :disabled="busy || !filePath || steps.length === 0"
              @click="executeRecipe"
            >
              <Play class="h-3.5 w-3.5" /> 开始执行
            </UiButton>
          </div>
        </div>

        <div class="mb-3.5 grid grid-cols-1 gap-2.5 sm:grid-cols-3">
          <button
            v-for="p in PRESET_CARDS"
            :key="p.id"
            type="button"
            class="flex cursor-pointer flex-col items-start rounded-lg border px-3 py-2 text-left transition"
            :class="
              activePreset === p.id
                ? 'border-[var(--primary)]/50 bg-[var(--primary)]/10 text-[var(--foreground)]'
                : 'border-[var(--border)] bg-[var(--canvas)]/60 text-[var(--foreground)]/85 hover:border-[var(--primary)]/35 hover:bg-[var(--muted)]/50'
            "
            @click="applyPreset(p.id)"
          >
            <span class="text-xs font-medium">{{ p.title }}</span>
            <span class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">{{ p.desc }}</span>
          </button>
        </div>

        <div class="mb-3">
          <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>流程名称</span>
            <input v-model="recipeName" class="ot-input w-full" placeholder="输入流程名称" />
          </label>
        </div>

        <RecipeFlowPreview
          v-if="steps.length > 0"
          class="mb-3"
          :steps="steps"
          :step-labels="STEP_LABELS"
          :report="report"
        />

        <div class="flex flex-col gap-2">
          <div
            v-for="(step, idx) in steps"
            :key="`${step.kind}-${idx}`"
            class="ot-tile flex items-center justify-between gap-3"
          >
            <div class="flex items-center gap-2.5 text-xs">
              <span
                class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[var(--primary)]/15 font-mono text-[11px] font-semibold text-[var(--primary)]"
              >
                {{ idx + 1 }}
              </span>
              <Workflow class="h-3.5 w-3.5 text-[var(--muted-foreground)]" />
              <span class="font-medium text-[var(--foreground)]">{{ STEP_LABELS[step.kind] }}</span>
            </div>
            <button
              type="button"
              class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--destructive)]"
              title="移除步骤"
              @click="removeStep(idx)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div
          class="mt-3.5 flex flex-wrap items-center gap-2 border-t border-[var(--border)]/50 pt-3 text-xs"
        >
          <select v-model="newStepKind" class="ot-select min-w-56">
            <option value="TRANSCODE">{{ STEP_LABELS.TRANSCODE }}</option>
            <option value="NORMALIZE">{{ STEP_LABELS.NORMALIZE }}</option>
            <option value="CLEAN">{{ STEP_LABELS.CLEAN }}</option>
            <option value="MASK">{{ STEP_LABELS.MASK }}</option>
            <option value="SPLIT">{{ STEP_LABELS.SPLIT }}</option>
            <option value="COMPRESS_GZIP">{{ STEP_LABELS.COMPRESS_GZIP }}</option>
            <option value="GENERATE_CHK">{{ STEP_LABELS.GENERATE_CHK }}</option>
          </select>
          <UiButton size="sm" @click="addStep"> <Plus class="h-3.5 w-3.5" /> 追加步骤 </UiButton>
        </div>
      </section>

      <section v-if="report" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div class="mb-3 flex items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <UiBadge tone="success">执行成功</UiBadge>
            <span class="text-xs font-medium text-[var(--foreground)]">{{
              report.recipeName
            }}</span>
          </div>
          <span class="font-mono text-xs tabular text-[var(--muted-foreground)]">
            总耗时 {{ formatDuration(report.elapsedMs) }}
          </span>
        </div>
        <div class="flex flex-col gap-2">
          <div
            v-for="item in report.stepResults"
            :key="item.stepIndex"
            class="ot-tile flex flex-wrap items-center justify-between gap-2 text-xs"
          >
            <div class="flex items-center gap-2">
              <UiBadge tone="primary">#{{ item.stepIndex }} {{ item.stepName }}</UiBadge>
              <span>{{ item.summary }}</span>
            </div>
            <span class="truncate font-mono text-[11px] text-[var(--muted-foreground)]">
              {{ item.outputPath }} · {{ formatDuration(item.elapsedMs) }}
            </span>
          </div>
        </div>
      </section>
    </template>
  </div>
</template>
