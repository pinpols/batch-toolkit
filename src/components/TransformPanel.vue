<script setup lang="ts">
import { ref } from 'vue'
import { Combine, Eraser, FileArchive, FileSliders, Languages, Scissors } from 'lucide-vue-next'

import FormatConvertTab from '@/components/FormatConvertTab.vue'
import TransformAlignTab from '@/components/TransformAlignTab.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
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
  TaskProgress,
  TranscodeReport,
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

const activeSubTab = ref<'clean' | 'split' | 'align' | 'format'>('clean')
const cleanReport = ref<CleanFileReport | null>(null)
const normalizeReport = ref<NormalizeReport | null>(null)
const splitReport = ref<SplitReport | null>(null)
const mergeReport = ref<MergeReport | null>(null)
const transcodeReport = ref<TranscodeReport | null>(null)
const gzipTransformReport = ref<GzipTransformReport | null>(null)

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

async function handleDetectEncoding() {
  if (!props.filePath) return
  try {
    const res = await detectEncoding(props.filePath)
    emit(
      'notify',
      'info',
      `字符集探测结果：${res.detected}（${res.hasBom ? '含 BOM' : '无 BOM'}，置信度 ${res.confidence}）`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function runTranscode() {
  if (!props.filePath || props.busy) return
  const out = await pickSavePath(deriveSiblingPath(props.filePath, 'utf8'))
  if (!out) return
  const taskId = createTaskId('transcode')
  emit('taskStart', taskId, '正在流式转码为 UTF-8…')
  try {
    transcodeReport.value = await transcodeFile(
      taskId,
      props.filePath,
      {
        outputPath: out,
        sourceEncoding: sourceEncoding.value,
        targetLineEnding: targetEol.value,
        stripUtf8Bom: true,
        generateChk: transcodeGenChk.value,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `转码完成（${transcodeReport.value.detectedEncoding} → UTF-8，写出 ${formatBytes(transcodeReport.value.bytesWritten)}）`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runGzip(decompress: boolean) {
  if (!props.filePath || props.busy) return
  const defaultOut = decompress
    ? props.filePath.replace(/\.gz$/i, '') || 'decompressed.csv'
    : `${props.filePath}.gz`
  const out = await pickSavePath(defaultOut)
  if (!out) return
  const taskId = createTaskId(decompress ? 'gunzip' : 'gzip')
  emit('taskStart', taskId, decompress ? '正在流式解压 .gz…' : '正在流式压缩为 .gz…')
  try {
    gzipTransformReport.value = decompress
      ? await decompressGzip(taskId, props.filePath, out, gzipGenChk.value, (p) =>
          emit('taskProgress', p),
        )
      : await compressGzip(taskId, props.filePath, out, gzipGenChk.value, (p) =>
          emit('taskProgress', p),
        )
    emit(
      'notify',
      'info',
      `${decompress ? '解压' : '压缩'}完成：${formatBytes(gzipTransformReport.value.inputBytes)} → ${formatBytes(gzipTransformReport.value.outputBytes)}`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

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
  <div class="flex flex-col gap-4">
    <!-- 4 段胶囊子页签：一屏直达，消除长页面滚动 -->
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div
        class="inline-flex flex-wrap items-center gap-1 rounded-lg bg-[var(--muted)] p-0.5 text-xs"
      >
        <button
          v-for="t in [
            { id: 'clean', label: '基础清洗与转码' },
            { id: 'split', label: '拆分与合并' },
            { id: 'align', label: '列对齐与定长' },
            { id: 'format', label: 'JSON 与 .bin 互转' },
          ] as const"
          :key="t.id"
          type="button"
          class="min-h-7 cursor-pointer rounded-md px-3 py-1 transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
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
    </div>

    <div v-show="activeSubTab === 'clean'" class="grid grid-cols-1 gap-4 lg:grid-cols-2">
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
            处理完成后会在同目录生成正常文件（<code class="text-[var(--foreground)]">.clean</code
            >）和异常文件（<code class="text-[var(--foreground)]">.bad</code>），不会改动原文件。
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

    <div v-show="activeSubTab === 'split'" class="grid grid-cols-1 gap-4 lg:grid-cols-2">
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

    <div v-show="activeSubTab === 'clean'" class="grid grid-cols-1 gap-4 lg:grid-cols-2">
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
            <UiButton
              size="sm"
              class="w-28 shrink-0 whitespace-nowrap"
              :disabled="busy || !filePath"
              @click="runTranscode"
            >
              <Languages class="h-3.5 w-3.5" /> 执行转码
            </UiButton>
          </div>
          <div class="flex flex-wrap items-center gap-3 text-xs">
            <label class="inline-flex items-center gap-2">
              <span class="text-[var(--muted-foreground)]">源编码</span>
              <select v-model="sourceEncoding" class="ot-select">
                <option value="AUTO">自动探测</option>
                <option value="GB18030">GB18030</option>
                <option value="GBK">GBK</option>
                <option value="UTF16_LE">UTF-16LE</option>
                <option value="UTF16_BE">UTF-16BE</option>
                <option value="WINDOWS1252">Windows-1252</option>
              </select>
            </label>
            <UiButton size="sm" variant="ghost" :disabled="!filePath" @click="handleDetectEncoding">
              探测编码
            </UiButton>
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

    <!-- v0.3 新增：分隔符列数对齐、定长字段检测/对齐与互转、按列分组拆分 -->
    <TransformAlignTab
      v-show="activeSubTab === 'align'"
      :file-path="filePath"
      :delimiter="delimiter"
      :busy="busy"
      @task-start="(id, label) => emit('taskStart', id, label)"
      @task-progress="(p) => emit('taskProgress', p)"
      @task-end="emit('taskEnd')"
      @notify="(k, m) => emit('notify', k, m)"
    />

    <!-- v0.3 新增：JSON/JSONL ↔ CSV 流式互转、无换行纯定长 .bin/.dat 互转与 Hex 预览 -->
    <FormatConvertTab
      v-show="activeSubTab === 'format'"
      :file-path="filePath"
      :delimiter="delimiter"
      :busy="busy"
      @task-start="(id, label) => emit('taskStart', id, label)"
      @task-progress="(p) => emit('taskProgress', p)"
      @task-end="emit('taskEnd')"
      @notify="(k, m) => emit('notify', k, m)"
    />
  </div>
</template>
