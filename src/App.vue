<script setup lang="ts">
import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'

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
    statusMessage.value = res.valid ? '✅ .chk 校验完全一致' : `❌ 校验失败：${res.mismatches.join('；')}`
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <main class="shell">
    <header class="topbar">
      <div>
        <h1>Batch Toolkit</h1>
        <p class="sub">纯离线大文件流式预检、.chk 校验与预览工具（零后端依赖）</p>
      </div>
      <div class="actions">
        <button class="btn primary" :disabled="busy" @click="pickFile">选择本地文件</button>
        <button class="btn" :disabled="busy || !filePath" @click="runInspect">重新预检</button>
        <button class="btn" :disabled="busy || !filePath" @click="runGenerateChk">生成 .chk</button>
        <button class="btn" :disabled="busy || !filePath" @click="runVerifyChk">校验 .chk</button>
      </div>
    </header>

    <section class="card controls">
      <label class="field wide">
        <span>当前文件</span>
        <input v-model="filePath" class="mono" placeholder="点击「选择本地文件」或粘贴绝对路径" />
      </label>
      <label class="field">
        <span>分隔符</span>
        <input v-model="delimiter" maxlength="1" class="mono" placeholder="," />
      </label>
      <label class="field">
        <span>定长字节宽（可选）</span>
        <input v-model="fixedWidth" class="mono" placeholder="留空不检" />
      </label>
    </section>

    <p v-if="error" class="banner error">{{ error }}</p>
    <p v-if="statusMessage" class="banner info">{{ statusMessage }}</p>

    <section v-if="report" class="card">
      <div class="kpi-grid">
        <div class="kpi"><span>文件大小</span><strong class="mono">{{ report.byteSize.toLocaleString() }} B</strong></div>
        <div class="kpi"><span>总行数</span><strong class="mono">{{ report.lineCount.toLocaleString() }}</strong></div>
        <div class="kpi"><span>非法 UTF-8 行</span><strong class="mono" :class="{ bad: report.invalidUtf8Lines > 0 }">{{ report.invalidUtf8Lines }}</strong></div>
        <div class="kpi"><span>格式不匹配行</span><strong class="mono" :class="{ bad: report.formatMismatchLines > 0 }">{{ report.formatMismatchLines }}</strong></div>
      </div>
      <div class="sha mono">SHA-256: {{ report.sha256 }}</div>

      <div v-if="report.issues.length > 0" class="table-wrap">
        <table>
          <thead><tr><th>行号</th><th>类型</th><th>详情</th></tr></thead>
          <tbody>
            <tr v-for="issue in report.issues" :key="`${issue.lineNumber}-${issue.kind}`">
              <td class="mono">{{ issue.lineNumber }}</td>
              <td class="mono">{{ issue.kind }}</td>
              <td>{{ issue.detail }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else class="ok-tip">✅ 未发现 UTF-8 编码或列数/定长格式异常。</p>
    </section>

    <section v-if="preview" class="card">
      <h2>前 {{ preview.lines.length }} 行流式预览</h2>
      <pre class="preview mono">{{ preview.lines.join('\n') }}</pre>
    </section>
  </main>
</template>

<style scoped>
.shell { max-width: 1040px; margin: 0 auto; padding: 20px; display: flex; flex-direction: column; gap: 14px; }
.topbar { display: flex; justify-content: space-between; align-items: center; gap: 16px; flex-wrap: wrap; }
h1 { margin: 0; font-size: 20px; }
h2 { margin: 0 0 8px; font-size: 14px; color: var(--muted); }
.sub { margin: 4px 0 0; font-size: 12px; color: var(--muted); }
.actions { display: flex; gap: 8px; flex-wrap: wrap; }
.btn { border: 1px solid var(--border); background: var(--surface); color: var(--text); padding: 7px 14px; border-radius: 8px; cursor: pointer; font-size: 13px; }
.btn.primary { background: var(--accent); color: #fff; border-color: transparent; }
.btn:disabled { opacity: 0.5; cursor: not-allowed; }
.card { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 14px; }
.controls { display: flex; gap: 12px; flex-wrap: wrap; }
.field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
.field.wide { flex: 1; min-width: 280px; }
.field input { padding: 7px 10px; border-radius: 8px; border: 1px solid var(--border); background: transparent; color: var(--text); }
.kpi-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 10px; }
.kpi { padding: 10px; border-radius: 8px; background: rgba(127, 127, 127, 0.08); display: flex; flex-direction: column; gap: 4px; }
.kpi span { font-size: 12px; color: var(--muted); }
.kpi strong { font-size: 18px; }
.kpi strong.bad { color: var(--danger); }
.sha { margin-top: 10px; font-size: 12px; color: var(--muted); word-break: break-all; }
.table-wrap { margin-top: 12px; overflow-x: auto; }
table { width: 100%; border-collapse: collapse; font-size: 12px; }
th, td { text-align: left; padding: 6px 8px; border-bottom: 1px solid var(--border); }
.ok-tip { margin: 12px 0 0; font-size: 13px; color: var(--ok); }
.banner { margin: 0; padding: 10px 12px; border-radius: 8px; font-size: 13px; }
.banner.error { background: rgba(217, 48, 37, 0.12); color: var(--danger); }
.banner.info { background: rgba(0, 113, 227, 0.12); color: var(--accent); }
.preview { margin: 0; max-height: 240px; overflow: auto; font-size: 12px; line-height: 1.5; background: rgba(127, 127, 127, 0.06); padding: 10px; border-radius: 8px; }
</style>
