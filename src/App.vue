<script setup lang="ts">
import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { CheckCircle2, FileCheck2, FileSearch, FolderOpen, RefreshCw, ShieldCheck } from 'lucide-vue-next'

interface LineIssue {
  lineNumber: number
  kind: string
  detail: string
}

interface FileInspectReport {
  fileName: string
  byteSize: number
  lineCount: number
  sha256: string
  invalidUtf8Lines: number
  formatMismatchLines: number
  expectedColumns: number | null
  issues: LineIssue[]
  healthy: boolean
}

interface FilePreview {
  fileName: string
  startLine: number
  lines: string[]
  hasMore: boolean
}

const filePath = ref('')
const delimiter = ref(',')
const fixedWidth = ref('')
const busy = ref(false)
const error = ref('')
const statusMessage = ref('')
const report = ref<FileInspectReport | null>(null)
const preview = ref<FilePreview | null>(null)

async function pickFile() {
  error.value = ''
  const selected = await open({ multiple: false, directory: false })
  if (typeof selected === 'string') {
    filePath.value = selected
    await runInspect()
  }
}

async function runInspect() {
  if (!filePath.value) return
  busy.value = true
  error.value = ''
  statusMessage.value = ''
  try {
    const fw = fixedWidth.value.trim() ? Number(fixedWidth.value.trim()) : null
    report.value = await invoke<FileInspectReport>('cmd_inspect_file', {
      path: filePath.value,
      options: {
        delimiter: delimiter.value ? delimiter.value[0] : null,
        fixedByteWidth: fw && fw > 0 ? fw : null,
        maxIssues: 50,
      },
    })
    preview.value = await invoke<FilePreview>('cmd_preview_lines', {
      path: filePath.value,
      startLine: 1,
      limit: 50,
    })
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function runGenerateChk() {
  if (!filePath.value) return
  busy.value = true
  error.value = ''
  try {
    const [chkPath] = await invoke<[string, unknown]>('cmd_generate_chk', { path: filePath.value })
    statusMessage.value = `已生成校验文件：${chkPath}`
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function runVerifyChk() {
  if (!filePath.value) return
  busy.value = true
  error.value = ''
  try {
    const res = await invoke<{ valid: boolean; mismatches: string[] }>('cmd_verify_chk', {
      path: filePath.value,
      chkPath: null,
    })
    statusMessage.value = res.valid ? '校验通过：.chk 与数据文件完全一致' : `校验失败：${res.mismatches.join('；')}`
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <main class="mx-auto flex max-w-5xl flex-col gap-4 p-5">
    <header class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-xl font-semibold tracking-tight">Batch Toolkit</h1>
        <p class="mt-0.5 text-xs text-[var(--muted-foreground)]">
          纯离线大文件流式预检、.chk 校验与预览工具（零后端依赖）
        </p>
      </div>
      <div class="flex flex-wrap gap-2">
        <button
          class="inline-flex items-center gap-1.5 rounded-lg bg-[var(--primary)] px-3.5 py-2 text-xs font-medium text-white transition hover:opacity-90 disabled:opacity-50"
          :disabled="busy"
          @click="pickFile"
        >
          <FolderOpen class="h-3.5 w-3.5" /> 选择本地文件
        </button>
        <button
          class="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border)] bg-[var(--card)] px-3 py-2 text-xs font-medium transition hover:opacity-80 disabled:opacity-50"
          :disabled="busy || !filePath"
          @click="runInspect"
        >
          <RefreshCw class="h-3.5 w-3.5" /> 重新预检
        </button>
        <button
          class="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border)] bg-[var(--card)] px-3 py-2 text-xs font-medium transition hover:opacity-80 disabled:opacity-50"
          :disabled="busy || !filePath"
          @click="runGenerateChk"
        >
          <FileCheck2 class="h-3.5 w-3.5" /> 生成 .chk
        </button>
        <button
          class="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border)] bg-[var(--card)] px-3 py-2 text-xs font-medium transition hover:opacity-80 disabled:opacity-50"
          :disabled="busy || !filePath"
          @click="runVerifyChk"
        >
          <ShieldCheck class="h-3.5 w-3.5" /> 校验 .chk
        </button>
      </div>
    </header>

    <section class="flex flex-wrap gap-3 rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <label class="flex min-w-[280px] flex-1 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
        <span>当前文件</span>
        <input
          v-model="filePath"
          class="rounded-lg border border-[var(--border)] bg-transparent px-3 py-1.5 font-mono text-xs text-[var(--foreground)] outline-none focus:border-[var(--primary)]"
          placeholder="点击「选择本地文件」或粘贴绝对路径"
        />
      </label>
      <label class="flex w-28 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
        <span>分隔符</span>
        <input
          v-model="delimiter"
          maxlength="1"
          class="rounded-lg border border-[var(--border)] bg-transparent px-3 py-1.5 font-mono text-xs text-[var(--foreground)] outline-none focus:border-[var(--primary)]"
          placeholder=","
        />
      </label>
      <label class="flex w-40 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
        <span>定长字节宽（可选）</span>
        <input
          v-model="fixedWidth"
          class="rounded-lg border border-[var(--border)] bg-transparent px-3 py-1.5 font-mono text-xs text-[var(--foreground)] outline-none focus:border-[var(--primary)]"
          placeholder="留空不检"
        />
      </label>
    </section>

    <p v-if="error" class="rounded-lg bg-red-500/10 px-3.5 py-2.5 text-xs text-[var(--destructive)]">
      {{ error }}
    </p>
    <p v-if="statusMessage" class="rounded-lg bg-blue-500/10 px-3.5 py-2.5 text-xs text-[var(--primary)]">
      {{ statusMessage }}
    </p>

    <section v-if="report" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <div class="rounded-lg bg-zinc-500/10 p-3">
          <div class="text-xs text-[var(--muted-foreground)]">文件大小</div>
          <div class="mt-1 font-mono text-lg font-semibold tabular">{{ report.byteSize.toLocaleString() }} B</div>
        </div>
        <div class="rounded-lg bg-zinc-500/10 p-3">
          <div class="text-xs text-[var(--muted-foreground)]">总行数</div>
          <div class="mt-1 font-mono text-lg font-semibold tabular">{{ report.lineCount.toLocaleString() }}</div>
        </div>
        <div class="rounded-lg bg-zinc-500/10 p-3">
          <div class="text-xs text-[var(--muted-foreground)]">非法 UTF-8 行</div>
          <div
            class="mt-1 font-mono text-lg font-semibold tabular"
            :class="{ 'text-[var(--destructive)]': report.invalidUtf8Lines > 0 }"
          >
            {{ report.invalidUtf8Lines }}
          </div>
        </div>
        <div class="rounded-lg bg-zinc-500/10 p-3">
          <div class="text-xs text-[var(--muted-foreground)]">格式不匹配行</div>
          <div
            class="mt-1 font-mono text-lg font-semibold tabular"
            :class="{ 'text-[var(--destructive)]': report.formatMismatchLines > 0 }"
          >
            {{ report.formatMismatchLines }}
          </div>
        </div>
      </div>

      <div class="mt-3 break-all font-mono text-xs text-[var(--muted-foreground)]">
        SHA-256: {{ report.sha256 }}
      </div>

      <div v-if="report.issues.length > 0" class="mt-3 overflow-x-auto">
        <table class="w-full border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border)] text-[var(--muted-foreground)]">
              <th class="whitespace-nowrap py-2 pr-4 font-medium">行号</th>
              <th class="whitespace-nowrap py-2 pr-4 font-medium">类型</th>
              <th class="py-2 font-medium">详情</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="issue in report.issues"
              :key="`${issue.lineNumber}-${issue.kind}`"
              class="border-b border-[var(--border)]/60"
            >
              <td class="py-1.5 pr-4 font-mono tabular">{{ issue.lineNumber }}</td>
              <td class="py-1.5 pr-4 font-mono">{{ issue.kind }}</td>
              <td class="py-1.5">{{ issue.detail }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <div v-else class="mt-3 inline-flex items-center gap-1.5 text-xs text-[var(--success)]">
        <CheckCircle2 class="h-4 w-4" /> 未发现 UTF-8 编码或列数/定长格式异常。
      </div>
    </section>

    <section v-if="preview" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="mb-2 flex items-center gap-1.5 text-xs font-medium text-[var(--muted-foreground)]">
        <FileSearch class="h-3.5 w-3.5" /> 前 {{ preview.lines.length }} 行流式预览
      </div>
      <pre class="max-h-64 overflow-auto rounded-lg bg-zinc-500/10 p-3 font-mono text-xs leading-relaxed">{{
        preview.lines.join('\n')
      }}</pre>
    </section>
  </main>
</template>
