<script setup lang="ts">
import { ref, watch } from 'vue'
import { Combine, Eraser, FileArchive, FileSliders, Languages, Scissors } from 'lucide-vue-next'

import FormatConvertTab from '@/components/FormatConvertTab.vue'
import TransformAlignTab from '@/components/TransformAlignTab.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import UiTabs from '@/components/ui/UiTabs.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { deriveSiblingPath, formatBytes } from '@/lib/format'
import {
  cleanFile,
  compressGzip,
  createTaskId,
  decompressGzip,
  detectEncoding,
  mergeFiles,
  normalizeFile,
  pickLocalDirectory,
  pickMultipleFiles,
  pickSavePath,
  splitFile,
  transcodeFile,
} from '@/lib/ipc'
import type {
  CleanFileReport,
  GzipTransformReport,
  MergeReport,
  NormalizeReport,
  SourceEncoding,
  SplitReport,
  TargetLineEnding,
  TaskOutcome,
  TaskProgress,
  TranscodeReport,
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

const activeSubTab = ref<'clean' | 'split' | 'align' | 'format'>('clean')
const cleanReport = ref<CleanFileReport | null>(null)
const normalizeReport = ref<NormalizeReport | null>(null)
const splitReport = ref<SplitReport | null>(null)
const mergeReport = ref<MergeReport | null>(null)
const transcodeReport = ref<TranscodeReport | null>(null)
const gzipTransformReport = ref<GzipTransformReport | null>(null)
let fileEpoch = 0

watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  () => {
    fileEpoch += 1
    cleanReport.value = null
    normalizeReport.value = null
    splitReport.value = null
    transcodeReport.value = null
    gzipTransformReport.value = null
  },
)

const targetEol = ref<TargetLineEnding>('LF')
const stripBom = ref(true)
const splitMaxLines = ref(100000)
const splitPreserveHeader = ref(true)
const splitGenChk = ref(true)
const mergeSkipHeaders = ref(true)
const mergeGenChk = ref(true)
const sourceEncoding = ref<SourceEncoding>('AUTO')
const transcodeGenChk = ref(true)
const gzipGenChk = ref(true)
const ENCODING_OPTIONS: [SourceEncoding, string][] = [
  ['AUTO', '自动探测'],
  ['GB18030', 'GB18030'],
  ['GBK', 'GBK'],
  ['UTF16_LE', 'UTF-16LE'],
  ['UTF16_BE', 'UTF-16BE'],
  ['WINDOWS1252', 'Windows-1252'],
]
const isFileActive = (epoch: number, path: string) => epoch === fileEpoch && props.filePath === path

async function handleDetectEncoding() {
  const targetPath = props.filePath
  if (!targetPath) return
  const epoch = fileEpoch
  try {
    const res = await detectEncoding(targetPath)
    if (!isFileActive(epoch, targetPath)) return
    emit(
      'notify',
      'info',
      `字符集探测结果：${res.detected}（${res.hasBom ? '含 BOM' : '无 BOM'}，置信度 ${res.confidence}）`,
    )
  } catch (e) {
    if (isFileActive(epoch, targetPath)) emit('notify', 'error', String(e))
  }
}

async function runStreamTask(
  prefix: string,
  label: string,
  inputPath: string | null,
  fileScoped: boolean,
  runner: (
    taskId: string,
    onProgress: (p: TaskProgress) => void,
    isCurrent: () => boolean,
  ) => Promise<string | null>,
) {
  const taskId = createTaskId(prefix)
  const epoch = fileEpoch
  const isCurrent = () => !fileScoped || isFileActive(epoch, inputPath ?? '')
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, label, inputPath)
  try {
    const summary = await runner(taskId, (p) => emit('taskProgress', taskId, p), isCurrent)
    outcome = { status: 'success', summary: summary ?? undefined }
    if (summary && isCurrent()) emit('notify', 'info', summary)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (isCurrent()) emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runTranscode() {
  const src = props.filePath
  if (!src || props.busy) return
  const epoch = fileEpoch
  const out = await pickSavePath(deriveSiblingPath(src, 'utf8'))
  if (!out || props.busy || !isFileActive(epoch, src)) return
  transcodeReport.value = null
  const opts = {
    outputPath: out,
    sourceEncoding: sourceEncoding.value,
    targetLineEnding: targetEol.value,
    stripUtf8Bom: true,
    generateChk: transcodeGenChk.value,
  }
  await runStreamTask('transcode', '正在流式转码为 UTF-8…', src, true, async (id, onP, cur) => {
    const res = await transcodeFile(id, src, opts, onP)
    if (cur()) transcodeReport.value = res
    return `转码完成（${res.detectedEncoding} → UTF-8，写出 ${formatBytes(res.bytesWritten)}）`
  })
}

async function runGzip(decompress: boolean) {
  const src = props.filePath
  if (!src || props.busy) return
  const epoch = fileEpoch
  const out = await pickSavePath(
    decompress ? src.replace(/\.gz$/i, '') || 'decompressed.csv' : `${src}.gz`,
  )
  if (!out || props.busy || !isFileActive(epoch, src)) return
  gzipTransformReport.value = null
  await runStreamTask(
    decompress ? 'gunzip' : 'gzip',
    decompress ? '正在流式解压 .gz…' : '正在流式压缩为 .gz…',
    src,
    true,
    async (id, onP, cur) => {
      const res = decompress
        ? await decompressGzip(id, src, out, gzipGenChk.value, onP)
        : await compressGzip(id, src, out, gzipGenChk.value, onP)
      if (cur()) gzipTransformReport.value = res
      return `${decompress ? '解压' : '压缩'}完成：${formatBytes(res.inputBytes)} → ${formatBytes(res.outputBytes)}`
    },
  )
}

async function runClean() {
  const src = props.filePath
  if (!src || props.busy) return
  cleanReport.value = null
  const opts = {
    delimiter: props.delimiter?.[0] ?? ',',
    csvQuoted: true,
    fixedByteWidth: null,
    maxIssues: 50,
    skipHeaderLines: 0,
    skipFooterLines: 0,
  }
  await runStreamTask('clean', '正在流式剥离坏行…', src, true, async (id, onP, cur) => {
    const res = await cleanFile(
      id,
      src,
      deriveSiblingPath(src, 'clean'),
      deriveSiblingPath(src, 'bad'),
      opts,
      onP,
    )
    if (cur()) cleanReport.value = res
    return `剥离完成：合法 ${res.cleanLines.toLocaleString()} 行，异常 ${res.badLines.toLocaleString()} 行`
  })
}

async function runNormalize() {
  const src = props.filePath
  if (!src || props.busy) return
  const epoch = fileEpoch
  const out = await pickSavePath(deriveSiblingPath(src, 'normalized'))
  if (!out || props.busy || !isFileActive(epoch, src)) return
  normalizeReport.value = null
  const opts = { outputPath: out, targetLineEnding: targetEol.value, stripUtf8Bom: stripBom.value }
  await runStreamTask('norm', '正在流式去 BOM 并规范化换行符…', src, true, async (id, onP, cur) => {
    const res = await normalizeFile(id, src, opts, onP)
    if (cur()) normalizeReport.value = res
    return `规范化写出完成：${res.outputPath}`
  })
}

async function runSplit() {
  const src = props.filePath
  if (!src || props.busy) return
  const epoch = fileEpoch
  const outDir = await pickLocalDirectory()
  if (!outDir || props.busy || !isFileActive(epoch, src)) return
  splitReport.value = null
  const opts = {
    outputDir: outDir,
    maxLines: Math.max(1, Number(splitMaxLines.value) || 100000),
    maxBytes: null,
    preserveHeader: splitPreserveHeader.value,
    generateChk: splitGenChk.value,
  }
  await runStreamTask('split', '正在流式分片大文件…', src, true, async (id, onP, cur) => {
    const res = await splitFile(id, src, opts, onP)
    if (cur()) splitReport.value = res
    return `分片完成：共生成 ${res.shardCount} 个分片`
  })
}

async function runMerge() {
  if (props.busy) return
  const inputs = await pickMultipleFiles()
  if (inputs.length < 2) return emit('notify', 'error', '请至少选择 2 个要合并的文件')
  const out = await pickSavePath('merged.csv')
  if (!out || props.busy) return
  mergeReport.value = null
  const opts = {
    inputPaths: inputs,
    outputPath: out,
    skipSubsequentHeaders: mergeSkipHeaders.value,
    generateChk: mergeGenChk.value,
  }
  await runStreamTask(
    'merge',
    `正在流式合并 ${inputs.length} 个文件…`,
    inputs[0] ?? null,
    false,
    async (id, onP) => {
      const res = await mergeFiles(id, opts, onP)
      mergeReport.value = res
      return `合并完成：共 ${res.totalLines.toLocaleString()} 行（${formatBytes(res.totalBytes)}）`
    },
  )
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- 4 段胶囊子页签：一屏直达，消除长页面滚动 -->
    <div class="flex flex-wrap items-center justify-between gap-2">
      <UiTabs
        v-model="activeSubTab"
        :items="[
          { id: 'clean', label: '基础清洗与转码' },
          { id: 'split', label: '拆分与合并' },
          { id: 'align', label: '列对齐与定长' },
          { id: 'format', label: 'JSON 与 .bin 互转' },
        ]"
      />
    </div>

    <div v-show="activeSubTab === 'clean'" class="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
      <section
        class="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
      >
        <div>
          <div
            class="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
          >
            <div class="min-w-0">
              <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                分离正常行与异常行
              </h2>
              <p class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                挑出乱码或错列行，分别保存为 .clean 与 .bad
              </p>
            </div>
            <UiButton
              variant="primary"
              size="sm"
              class="w-28 shrink-0 whitespace-nowrap"
              :disabled="busy || !filePath"
              @click="runClean"
            >
              <Eraser class="h-3.5 w-3.5" /> 开始分离
            </UiButton>
          </div>
          <p class="text-xs leading-relaxed text-[var(--muted-foreground)]">
            输出至同目录 <code>.clean</code> 与 <code>.bad</code>，不改动原文件。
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
            class="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
          >
            <div class="min-w-0">
              <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                清理文件头并统一换行
              </h2>
              <p class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                去除隐藏的 UTF-8 BOM，统一输出 LF 或 CRLF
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
    </div>

    <div v-show="activeSubTab === 'split'" class="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
      <section
        class="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
      >
        <div>
          <div
            class="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
          >
            <div class="min-w-0">
              <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                大文件拆分
              </h2>
              <p class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                按指定行数拆成多个小文件，可自动带表头和 .chk
              </p>
            </div>
            <UiButton
              size="sm"
              class="w-28 shrink-0 whitespace-nowrap"
              :disabled="busy || !filePath"
              @click="runSplit"
            >
              <Scissors class="h-3.5 w-3.5" /> 开始拆分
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
              <input
                v-model="splitPreserveHeader"
                type="checkbox"
                class="accent-[var(--primary)]"
              />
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
            class="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
          >
            <div class="min-w-0">
              <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                多文件合并
              </h2>
              <p class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                按顺序合并多个文件，自动跳过重复表头并生成 .chk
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

    <div v-show="activeSubTab === 'clean'" class="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
      <section
        class="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
      >
        <div>
          <div
            class="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
          >
            <div class="min-w-0">
              <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                文件编码转换（转为 UTF-8）
              </h2>
              <p class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                将 GBK / GB18030 / UTF-16 等旧编码安全转为 UTF-8
              </p>
            </div>
            <div class="flex shrink-0 items-center gap-1.5">
              <UiButton
                size="sm"
                variant="secondary"
                :disabled="!filePath"
                @click="handleDetectEncoding"
              >
                探测编码
              </UiButton>
              <UiButton
                size="sm"
                class="w-24 shrink-0"
                :disabled="busy || !filePath"
                @click="runTranscode"
              >
                <Languages class="h-3.5 w-3.5" /> 执行转码
              </UiButton>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-3 text-xs">
            <label class="inline-flex items-center gap-2">
              <span class="text-[var(--muted-foreground)]">源编码</span>
              <select v-model="sourceEncoding" class="ot-select">
                <option v-for="[val, label] in ENCODING_OPTIONS" :key="val" :value="val">
                  {{ label }}
                </option>
              </select>
            </label>
            <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input v-model="transcodeGenChk" type="checkbox" class="accent-[var(--primary)]" />
              <span>生成 .chk</span>
            </label>
          </div>
        </div>
        <div v-if="transcodeReport" class="mt-3 font-mono text-[11px] text-[var(--success)]">
          {{ transcodeReport.detectedEncoding }} → UTF-8（{{
            formatBytes(transcodeReport.bytesWritten)
          }}）
        </div>
      </section>

      <section
        class="flex flex-col justify-between rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
      >
        <div>
          <div
            class="mb-3.5 flex min-h-12 items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
          >
            <div class="min-w-0">
              <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                .gz 压缩与解压
              </h2>
              <p class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]">
                流式压缩或解压大体积 .gz 文件，支持同步生成 .chk
              </p>
            </div>
            <div class="flex shrink-0 gap-1.5">
              <UiButton
                size="sm"
                class="w-16 shrink-0 whitespace-nowrap"
                :disabled="busy || !filePath"
                @click="runGzip(false)"
              >
                <FileArchive class="h-3.5 w-3.5" /> 压缩
              </UiButton>
              <UiButton
                size="sm"
                class="w-16 shrink-0 whitespace-nowrap"
                :disabled="busy || !filePath"
                @click="runGzip(true)"
              >
                解压
              </UiButton>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-3 text-xs">
            <label class="inline-flex h-8 cursor-pointer items-center gap-1.5">
              <input v-model="gzipGenChk" type="checkbox" class="accent-[var(--primary)]" />
              <span>输出后自动生成 .chk</span>
            </label>
          </div>
        </div>
        <div v-if="gzipTransformReport" class="mt-3 font-mono text-[11px] text-[var(--success)]">
          {{ formatBytes(gzipTransformReport.inputBytes) }} →
          {{ formatBytes(gzipTransformReport.outputBytes) }}
        </div>
      </section>
    </div>

    <TransformAlignTab
      v-show="activeSubTab === 'align'"
      :file-path="filePath"
      :file-version="fileVersion"
      :delimiter="delimiter"
      :busy="busy"
      @task-start="(id, label, p) => emit('taskStart', id, label, p)"
      @task-progress="(id, p) => emit('taskProgress', id, p)"
      @task-end="(id, o) => emit('taskEnd', id, o)"
      @notify="(k, m) => emit('notify', k, m)"
    />
    <FormatConvertTab
      v-show="activeSubTab === 'format'"
      :file-path="filePath"
      :file-version="fileVersion"
      :delimiter="delimiter"
      :busy="busy"
      @task-start="(id, label, p) => emit('taskStart', id, label, p)"
      @task-progress="(id, p) => emit('taskProgress', id, p)"
      @task-end="(id, o) => emit('taskEnd', id, o)"
      @notify="(k, m) => emit('notify', k, m)"
    />
  </div>
</template>
