<script setup lang="ts">
import { ref, watch } from 'vue'
import { Download, FileCheck2, FolderSearch, ShieldCheck } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { taskErrorOutcome } from '@/composables/useTaskQueue'
import { formatBytes } from '@/lib/format'
import {
  createTaskId,
  generateChk,
  pickLocalDirectory,
  pickSavePath,
  verifyChk,
  verifyDirectoryChk,
  writeTextFile,
} from '@/lib/ipc'
import type {
  ChkManifest,
  ChkVerifyResult,
  DirectoryChkVerifyReport,
  TaskOutcome,
  TaskProgress,
} from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  fileVersion?: number
  busy: boolean
  droppedDir?: string
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string, inputPath?: string | null]
  taskProgress: [taskId: string, progress: TaskProgress]
  taskEnd: [taskId: string, outcome?: TaskOutcome]
  notify: [kind: 'info' | 'error', message: string]
}>()

const schemaVersion = ref<'file-sidecar-manifest-v1' | 'dispatch-sidecar-manifest-v1'>(
  'file-sidecar-manifest-v1',
)
const bizDate = ref('')
const batchNo = ref('')
const fileGroupCode = ref('')
const tenantId = ref('')
const generatedManifest = ref<ChkManifest | null>(null)
const verifyResult = ref<ChkVerifyResult | null>(null)
const dirReport = ref<DirectoryChkVerifyReport | null>(null)
let fileRequestSeq = 0
let dirRequestSeq = 0

// 切换、同路径重开或清空文件时立即清理单文件 .chk 生成与验签结果，并作废在途响应
watch(
  () => [props.filePath, props.fileVersion ?? 0] as const,
  () => {
    fileRequestSeq += 1
    generatedManifest.value = null
    verifyResult.value = null
  },
)

function arrivalStatusLabel(status: string): string {
  if (status === 'VERIFIED') return '校验通过'
  if (status === 'MISSING_CHK') return '缺少 .chk'
  return '完整性失败'
}

async function runGenerate() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const taskId = createTaskId('chk-gen')
  const seq = ++fileRequestSeq
  generatedManifest.value = null
  const targetSchema = schemaVersion.value
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式计算 SHA-256 并生成 .chk…', targetPath)
  try {
    const [chkPath, manifest] = await generateChk(
      taskId,
      targetPath,
      {
        schemaVersion: targetSchema,
        bizDate: bizDate.value.trim() || null,
        batchNo: batchNo.value.trim() || null,
        fileGroupCode: fileGroupCode.value.trim() || null,
        tenantId: tenantId.value.trim() || null,
      },
      (p) => emit('taskProgress', taskId, p),
    )
    const msg = `已生成合规 ${targetSchema}：${chkPath}`
    outcome = { status: 'success', summary: msg, outputPath: chkPath }
    if (seq !== fileRequestSeq || props.filePath !== targetPath) return
    generatedManifest.value = manifest
    emit('notify', 'info', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (seq !== fileRequestSeq || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runVerify() {
  const targetPath = props.filePath
  if (!targetPath || props.busy) return
  const taskId = createTaskId('chk-verify')
  const seq = ++fileRequestSeq
  verifyResult.value = null
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在流式核验数据文件与 .chk…', targetPath)
  try {
    const res = await verifyChk(taskId, targetPath, null, (p) => emit('taskProgress', taskId, p))
    const msg = res.valid
      ? '验签通过：SHA-256、字节数、文件名与记录数全部一致'
      : `验签失败：${res.mismatches.join('；')}`
    outcome = res.valid ? { status: 'success', summary: msg } : { status: 'error', message: msg }
    if (seq !== fileRequestSeq || props.filePath !== targetPath) return
    verifyResult.value = res
    emit('notify', res.valid ? 'info' : 'error', msg)
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (seq !== fileRequestSeq || props.filePath !== targetPath) return
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

async function runVerifyDirectory(overrideDir?: string) {
  if (props.busy) return
  const dir = overrideDir || (await pickLocalDirectory())
  if (!dir || props.busy) return
  const taskId = createTaskId('chk-dir')
  const seq = ++dirRequestSeq
  dirReport.value = null
  let outcome: TaskOutcome | undefined
  emit('taskStart', taskId, '正在批量核验目录到达组 .chk…', dir)
  try {
    const res = await verifyDirectoryChk(taskId, dir)
    if (res.totalFiles === 0) {
      const msg = '目录内未找到待核验的数据文件'
      outcome = { status: 'success', summary: msg }
      if (seq === dirRequestSeq) {
        dirReport.value = res
        emit('notify', 'info', msg)
      }
    } else {
      const msg = `目录核验完成：共 ${res.totalFiles} 个文件，通过 ${res.verifiedCount}，缺失 .chk ${res.missingChkCount}，失败 ${res.failedCount}`
      outcome = res.allVerified
        ? { status: 'success', summary: msg }
        : { status: 'error', message: msg }
      if (seq === dirRequestSeq) {
        dirReport.value = res
        emit('notify', res.allVerified ? 'info' : 'error', msg)
      }
    }
  } catch (e) {
    outcome = taskErrorOutcome(e)
    if (seq === dirRequestSeq) emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd', taskId, outcome)
  }
}

watch(
  () => props.droppedDir,
  (dir) => {
    if (dir) void runVerifyDirectory(dir)
  },
  { immediate: true },
)

async function exportArrivalSummary() {
  if (!dirReport.value) return
  const snapshot = dirReport.value
  const snapshotSeq = dirRequestSeq
  const target = await pickSavePath('arrival-group-summary.json')
  if (!target || dirRequestSeq !== snapshotSeq) return
  try {
    await writeTextFile(
      target,
      JSON.stringify(
        {
          exportedAt: new Date().toISOString(),
          summaryVersion: 'arrival-group-summary-v1',
          ...snapshot,
        },
        null,
        2,
      ),
    )
    emit('notify', 'info', `到达组核验清单已导出至：${target}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div
        class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
      >
        <div>
          <div class="flex items-center gap-2">
            <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              .chk 校验清单生成与核验
            </h2>
            <select v-model="schemaVersion" class="ot-select h-6 pl-2 pr-7 text-[11px]">
              <option value="file-sidecar-manifest-v1">接收校验 (v1)</option>
              <option value="dispatch-sidecar-manifest-v1">发送回盘 (v1)</option>
            </select>
          </div>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            生成或核对配套 .chk 校验文件，统一使用 SHA-256 指纹，自动拦截不安全配置
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <UiButton
            variant="primary"
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            :title="!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined"
            @click="runGenerate"
          >
            <FileCheck2 class="h-3.5 w-3.5" /> 生成 .chk
          </UiButton>
          <UiButton
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            :title="!filePath ? '请先拖入文件或点击顶栏「打开文件」(⌘O)' : undefined"
            @click="runVerify"
          >
            <ShieldCheck class="h-3.5 w-3.5" /> 核验 .chk
          </UiButton>
          <UiButton
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy"
            @click="runVerifyDirectory()"
          >
            <FolderSearch class="h-3.5 w-3.5" /> 核验目录
          </UiButton>
        </div>
      </div>

      <div class="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>业务日期</span>
          <input v-model="bizDate" class="ot-input" placeholder="YYYY-MM-DD" />
        </label>
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>批次号</span>
          <input v-model="batchNo" class="ot-input" placeholder="选填" />
        </label>
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>文件分组</span>
          <input v-model="fileGroupCode" class="ot-input" placeholder="选填" />
        </label>
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>租户编号</span>
          <input v-model="tenantId" class="ot-input" placeholder="选填" />
        </label>
      </div>
    </section>

    <section
      v-if="verifyResult"
      class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div class="mb-2 flex items-center gap-2">
        <UiBadge :tone="verifyResult.valid ? 'success' : 'destructive'">
          {{ verifyResult.valid ? '校验通过' : '校验不通过' }}
        </UiBadge>
        <span class="truncate font-mono text-xs text-[var(--muted-foreground)]">
          {{ verifyResult.chkPath }}
        </span>
      </div>
      <div class="grid grid-cols-1 gap-3 text-xs @2xl:grid-cols-2">
        <div class="ot-tile font-mono">
          <div class="mb-1 text-[11px] text-[var(--muted-foreground)]">清单记录值</div>
          <div>文件大小: {{ verifyResult.expected.sizeBytes.toLocaleString() }} B</div>
          <div class="break-all">SHA-256: {{ verifyResult.expected.checksumValue }}</div>
          <div v-if="verifyResult.expected.recordCount != null">
            记录行数: {{ verifyResult.expected.recordCount.toLocaleString() }}
          </div>
        </div>
        <div class="ot-tile font-mono">
          <div class="mb-1 text-[11px] text-[var(--muted-foreground)]">文件实际值</div>
          <div
            :class="{
              'font-semibold text-[var(--destructive)]':
                verifyResult.expected.sizeBytes !== verifyResult.actual.sizeBytes,
            }"
          >
            文件大小: {{ verifyResult.actual.sizeBytes.toLocaleString() }} B
          </div>
          <div
            class="break-all"
            :class="{
              'font-semibold text-[var(--destructive)]':
                verifyResult.expected.checksumValue.toLowerCase() !==
                verifyResult.actual.checksumValue.toLowerCase(),
            }"
          >
            SHA-256: {{ verifyResult.actual.checksumValue }}
          </div>
          <div
            v-if="verifyResult.actual.recordCount != null"
            :class="{
              'font-semibold text-[var(--destructive)]':
                verifyResult.expected.recordCount != null &&
                verifyResult.expected.recordCount !== verifyResult.actual.recordCount,
            }"
          >
            记录行数: {{ verifyResult.actual.recordCount.toLocaleString() }}
          </div>
        </div>
      </div>
    </section>

    <section
      v-if="generatedManifest"
      class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div class="mb-2 text-xs font-semibold text-[var(--foreground)]">已生成的 .chk 清单内容</div>
      <pre
        class="max-h-56 overflow-auto rounded-lg bg-[var(--muted)] p-3 font-mono text-xs leading-relaxed"
        >{{ JSON.stringify(generatedManifest, null, 2) }}</pre>
    </section>

    <section v-if="dirReport" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <UiBadge
            :tone="
              dirReport.totalFiles === 0 ? 'neutral' : dirReport.allVerified ? 'success' : 'warning'
            "
          >
            {{
              dirReport.totalFiles === 0
                ? '目录为空'
                : dirReport.allVerified
                  ? '全部校验通过'
                  : '存在缺失或异常文件'
            }}
          </UiBadge>
          <span class="font-mono text-xs text-[var(--muted-foreground)]">
            {{ dirReport.directory }}
          </span>
        </div>
        <div class="flex items-center gap-2">
          <span class="font-mono text-xs tabular text-[var(--muted-foreground)]">
            通过 {{ dirReport.verifiedCount }} / 缺 .chk {{ dirReport.missingChkCount }} / 失败
            {{ dirReport.failedCount }}
          </span>
          <UiButton size="sm" variant="ghost" @click="exportArrivalSummary">
            <Download class="h-3.5 w-3.5" /> 导出清单摘要
          </UiButton>
        </div>
      </div>
      <div class="overflow-x-auto">
        <table class="w-full border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border)] text-[var(--muted-foreground)]">
              <th class="py-2 pr-3 font-medium">文件名</th>
              <th class="py-2 pr-3 font-medium">大小</th>
              <th class="py-2 pr-3 font-medium">状态</th>
              <th class="py-2 font-medium">说明</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="item in dirReport.items"
              :key="item.filePath"
              class="border-b border-[var(--border)]/60"
            >
              <td class="py-1.5 pr-3 font-mono">{{ item.fileName }}</td>
              <td class="py-1.5 pr-3 font-mono tabular">
                {{ item.sizeBytes != null ? formatBytes(item.sizeBytes) : '-' }}
              </td>
              <td class="py-1.5 pr-3">
                <UiBadge
                  :tone="
                    item.status === 'VERIFIED'
                      ? 'success'
                      : item.status === 'MISSING_CHK'
                        ? 'warning'
                        : 'destructive'
                  "
                  :title="item.status"
                >
                  {{ arrivalStatusLabel(item.status) }}
                </UiBadge>
              </td>
              <td class="py-1.5">{{ item.detail }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>
