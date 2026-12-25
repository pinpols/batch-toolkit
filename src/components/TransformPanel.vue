<script setup lang="ts">
import { ref } from 'vue'
import { Combine, Eraser, FileSliders, Scissors } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import {
  cleanFile,
  createTaskId,
  mergeFiles,
  normalizeFile,
  pickLocalDirectory,
  pickMultipleFiles,
  pickSavePath,
  splitFile,
} from '@/lib/ipc'
import type {
  CleanFileReport,
  MergeReport,
  NormalizeReport,
  SplitReport,
  TargetLineEnding,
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

const cleanReport = ref<CleanFileReport | null>(null)
const normalizeReport = ref<NormalizeReport | null>(null)
const splitReport = ref<SplitReport | null>(null)
const mergeReport = ref<MergeReport | null>(null)

const targetEol = ref<TargetLineEnding>('LF')
const stripBom = ref(true)
const splitMaxLines = ref(100000)
const splitPreserveHeader = ref(true)
const splitGenChk = ref(true)
const mergeSkipHeaders = ref(true)
const mergeGenChk = ref(true)

async function runClean() {
  if (!props.filePath || props.busy) return
  const taskId = createTaskId('clean')
  const cleanOut = deriveSiblingPath(props.filePath, 'clean')
  const badOut = deriveSiblingPath(props.filePath, 'bad')
  emit('taskStart', taskId, '正在流式剥离坏行…')
  try {
    cleanReport.value = await cleanFile(
      taskId,
      props.filePath,
      cleanOut,
      badOut,
      {
        delimiter: props.delimiter ? props.delimiter[0] : ',',
        csvQuoted: true,
        fixedByteWidth: null,
        maxIssues: 50,
        skipHeaderLines: 0,
        skipFooterLines: 0,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `剥离完成：合法 ${cleanReport.value.cleanLines.toLocaleString()} 行，异常 ${cleanReport.value.badLines.toLocaleString()} 行`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runNormalize() {
  if (!props.filePath || props.busy) return
  const out = await pickSavePath(deriveSiblingPath(props.filePath, 'normalized'))
  if (!out) return
  const taskId = createTaskId('norm')
  emit('taskStart', taskId, '正在流式去 BOM 并规范化换行符…')
  try {
    normalizeReport.value = await normalizeFile(
      taskId,
      props.filePath,
      {
        outputPath: out,
        targetLineEnding: targetEol.value,
        stripUtf8Bom: stripBom.value,
      },
      (p) => emit('taskProgress', p),
    )
    emit('notify', 'info', `规范化写出完成：${normalizeReport.value.outputPath}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runSplit() {
  if (!props.filePath || props.busy) return
  const outDir = await pickLocalDirectory()
  if (!outDir) return
  const taskId = createTaskId('split')
  emit('taskStart', taskId, '正在流式分片大文件…')
  try {
    splitReport.value = await splitFile(
      taskId,
      props.filePath,
      {
        outputDir: outDir,
        maxLines: Math.max(1, Number(splitMaxLines.value) || 100000),
        maxBytes: null,
        preserveHeader: splitPreserveHeader.value,
        generateChk: splitGenChk.value,
      },
      (p) => emit('taskProgress', p),
    )
    emit('notify', 'info', `分片完成：共生成 ${splitReport.value.shardCount} 个分片`)
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runMerge() {
  if (props.busy) return
  const inputs = await pickMultipleFiles()
  if (inputs.length < 2) {
    emit('notify', 'error', '请至少选择 2 个要合并的文件')
    return
  }
  const out = await pickSavePath('merged.csv')
  if (!out) return
  const taskId = createTaskId('merge')
  emit('taskStart', taskId, `正在流式合并 ${inputs.length} 个文件…`)
  try {
    mergeReport.value = await mergeFiles(
      taskId,
      {
        inputPaths: inputs,
        outputPath: out,
        skipSubsequentHeaders: mergeSkipHeaders.value,
        generateChk: mergeGenChk.value,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `合并完成：共 ${mergeReport.value.totalLines.toLocaleString()} 行（${formatBytes(mergeReport.value.totalBytes)}）`,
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
    <section
      class="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div>
        <div
          class="mb-3.5 flex items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
        >
          <div class="min-w-0">
            <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              一键坏行剥离（.clean / .bad）
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              单趟流式拆分合法行与非法 UTF-8 / 错列行
            </p>
          </div>
          <UiButton
            variant="primary"
            size="sm"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runClean"
          >
            <Eraser class="h-3.5 w-3.5" /> 开始剥离
          </UiButton>
        </div>
        <p class="text-xs leading-relaxed text-[var(--muted-foreground)]">
          扫描当前文件并在同目录生成 <code class="text-[var(--foreground)]">.clean</code> 与
          <code class="text-[var(--foreground)]">.bad</code> 文件，不修改原文件。
        </p>
      </div>
      <div v-if="cleanReport" class="mt-3 flex flex-wrap gap-2 text-xs">
        <UiBadge tone="success">合法 {{ cleanReport.cleanLines.toLocaleString() }} 行</UiBadge>
        <UiBadge :tone="cleanReport.badLines > 0 ? 'destructive' : 'neutral'">
          坏行 {{ cleanReport.badLines.toLocaleString() }} 行
        </UiBadge>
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
              去 BOM 与换行符规范化
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              流式清除 UTF-8 BOM 并统一输出 LF / CRLF
            </p>
          </div>
          <UiButton
            size="sm"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runNormalize"
          >
            <FileSliders class="h-3.5 w-3.5" /> 执行转换
          </UiButton>
        </div>
        <div class="flex flex-wrap items-center gap-3 text-xs">
          <label class="inline-flex items-center gap-2">
            <span class="text-[var(--muted-foreground)]">目标换行</span>
            <select v-model="targetEol" class="ot-select">
              <option value="LF">LF (\n)</option>
              <option value="CRLF">CRLF (\r\n)</option>
            </select>
          </label>
          <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
            <input v-model="stripBom" type="checkbox" class="accent-[var(--primary)]" />
            <span>去除 UTF-8 BOM</span>
          </label>
        </div>
      </div>
      <div v-if="normalizeReport" class="mt-3 font-mono text-[11px] text-[var(--success)]">
        已写出 {{ normalizeReport.totalLines.toLocaleString() }} 行（{{
          formatBytes(normalizeReport.bytesWritten)
        }}）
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
              大文件流式分片（Split）
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              按行数切分为多个分片，可选复制表头与伴随 .chk
            </p>
          </div>
          <UiButton
            size="sm"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runSplit"
          >
            <Scissors class="h-3.5 w-3.5" /> 开始分片
          </UiButton>
        </div>
        <div class="flex flex-wrap items-center gap-3 text-xs">
          <label class="inline-flex items-center gap-2">
            <span class="text-[var(--muted-foreground)]">每片行数</span>
            <input
              v-model.number="splitMaxLines"
              type="number"
              min="1"
              class="ot-input w-28 tabular"
            />
          </label>
          <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
            <input v-model="splitPreserveHeader" type="checkbox" class="accent-[var(--primary)]" />
            <span>保留表头</span>
          </label>
          <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
            <input v-model="splitGenChk" type="checkbox" class="accent-[var(--primary)]" />
            <span>自动生成 .chk</span>
          </label>
        </div>
      </div>
      <div v-if="splitReport" class="mt-3 font-mono text-[11px] text-[var(--success)]">
        已切分为 {{ splitReport.shardCount }} 个分片（总计
        {{ splitReport.totalLines.toLocaleString() }} 行）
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
              多文件流式合并（Merge）
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              按顺序合并多个分片，自动去除重复表头并生成 .chk
            </p>
          </div>
          <UiButton
            size="sm"
            class="w-28 shrink-0 whitespace-nowrap"
            :disabled="busy"
            @click="runMerge"
          >
            <Combine class="h-3.5 w-3.5" /> 选择合并
          </UiButton>
        </div>
        <div class="flex flex-wrap items-center gap-3 text-xs">
          <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
            <input v-model="mergeSkipHeaders" type="checkbox" class="accent-[var(--primary)]" />
            <span>跳过后续文件表头</span>
          </label>
          <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
            <input v-model="mergeGenChk" type="checkbox" class="accent-[var(--primary)]" />
            <span>合并后生成 .chk</span>
          </label>
        </div>
      </div>
      <div v-if="mergeReport" class="mt-3 font-mono text-[11px] text-[var(--success)]">
        已合并 {{ mergeReport.inputCount }} 个文件 →
        {{ mergeReport.totalLines.toLocaleString() }} 行
      </div>
    </section>
  </div>
</template>
