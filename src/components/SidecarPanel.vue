<script setup lang="ts">
import { ref } from 'vue'
import { FileCheck2, FolderSearch, ShieldCheck } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { formatBytes } from '@/lib/format'
import {
  createTaskId,
  generateChk,
  pickLocalDirectory,
  verifyChk,
  verifyDirectoryChk,
} from '@/lib/ipc'
import type {
  ChkManifest,
  ChkVerifyResult,
  DirectoryChkVerifyReport,
  TaskProgress,
} from '@/types/toolkit'

const props = defineProps<{
  filePath: string
  busy: boolean
}>()

const emit = defineEmits<{
  taskStart: [taskId: string, label: string]
  taskProgress: [progress: TaskProgress]
  taskEnd: []
  notify: [kind: 'info' | 'error', message: string]
}>()

const bizDate = ref('')
const batchNo = ref('')
const fileGroupCode = ref('')
const tenantId = ref('')
const generatedManifest = ref<ChkManifest | null>(null)
const verifyResult = ref<ChkVerifyResult | null>(null)
const dirReport = ref<DirectoryChkVerifyReport | null>(null)

function arrivalStatusLabel(status: string): string {
  if (status === 'VERIFIED') return '校验通过'
  if (status === 'MISSING_CHK') return '缺少 .chk'
  return '完整性失败'
}

async function runGenerate() {
  if (!props.filePath || props.busy) return
  const taskId = createTaskId('chk-gen')
  emit('taskStart', taskId, '正在流式计算 SHA-256 并生成 .chk…')
  try {
    const [chkPath, manifest] = await generateChk(
      taskId,
      props.filePath,
      {
        bizDate: bizDate.value.trim() || null,
        batchNo: batchNo.value.trim() || null,
        fileGroupCode: fileGroupCode.value.trim() || null,
        tenantId: tenantId.value.trim() || null,
      },
      (p) => emit('taskProgress', p),
    )
    generatedManifest.value = manifest
    emit('notify', 'info', `已生成合规 file-sidecar-manifest-v1：${chkPath}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runVerify() {
  if (!props.filePath || props.busy) return
  const taskId = createTaskId('chk-verify')
  emit('taskStart', taskId, '正在流式核验数据文件与 .chk…')
  try {
    verifyResult.value = await verifyChk(taskId, props.filePath, null, (p) =>
      emit('taskProgress', p),
    )
    emit(
      'notify',
      verifyResult.value.valid ? 'info' : 'error',
      verifyResult.value.valid
        ? '验签通过：SHA-256、字节数、文件名与记录数全部一致'
        : `验签失败：${verifyResult.value.mismatches.join('；')}`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function runVerifyDirectory() {
  if (props.busy) return
  const dir = await pickLocalDirectory()
  if (!dir) return
  const taskId = createTaskId('chk-dir')
  emit('taskStart', taskId, '正在批量核验目录到达组 .chk…')
  try {
    dirReport.value = await verifyDirectoryChk(taskId, dir)
    emit(
      'notify',
      dirReport.value.allVerified ? 'info' : 'error',
      `目录核验完成：共 ${dirReport.value.totalFiles} 个文件，通过 ${dirReport.value.verifiedCount}，缺失 .chk ${dirReport.value.missingChkCount}，失败 ${dirReport.value.failedCount}`,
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
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <div class="flex items-center gap-2">
            <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              .chk 伴随清单生成与验签
            </h2>
            <UiBadge tone="primary">file-sidecar-manifest-v1</UiBadge>
          </div>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            遵循 batch-platform 交接契约：强制 SHA-256 校验，自动拦截 MD5 与路径穿越
          </p>
        </div>
        <div class="flex flex-wrap gap-2">
          <UiButton
            variant="primary"
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runGenerate"
          >
            <FileCheck2 class="h-3.5 w-3.5" /> 生成 .chk
          </UiButton>
          <UiButton
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy || !filePath"
            @click="runVerify"
          >
            <ShieldCheck class="h-3.5 w-3.5" /> 核验 .chk
          </UiButton>
          <UiButton
            size="sm"
            class="w-24 shrink-0 whitespace-nowrap"
            :disabled="busy"
            @click="runVerifyDirectory"
          >
            <FolderSearch class="h-3.5 w-3.5" /> 核验目录
          </UiButton>
        </div>
      </div>

      <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>业务日 bizDate</span>
          <input
            v-model="bizDate"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="YYYY-MM-DD"
          />
        </label>
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>批次号 batchNo</span>
          <input
            v-model="batchNo"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="可选"
          />
        </label>
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>到达组 fileGroupCode</span>
          <input
            v-model="fileGroupCode"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="可选"
          />
        </label>
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>租户 tenantId</span>
          <input
            v-model="tenantId"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="可选"
          />
        </label>
      </div>
    </section>

    <section
      v-if="verifyResult"
      class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div class="mb-2 flex items-center gap-2">
        <UiBadge :tone="verifyResult.valid ? 'success' : 'destructive'">
          {{ verifyResult.valid ? 'VERIFIED' : 'INTEGRITY_FAILED' }}
        </UiBadge>
        <span class="truncate font-mono text-xs text-[var(--muted-foreground)]">
          {{ verifyResult.chkPath }}
        </span>
      </div>
      <div class="grid grid-cols-1 gap-2 text-xs sm:grid-cols-2">
        <div class="rounded-lg bg-[var(--muted)] p-3 font-mono">
          <div class="mb-1 text-[11px] text-[var(--muted-foreground)]">.chk 声明值</div>
          <div>sizeBytes: {{ verifyResult.expected.sizeBytes.toLocaleString() }}</div>
          <div class="break-all">sha256: {{ verifyResult.expected.checksumValue }}</div>
          <div v-if="verifyResult.expected.recordCount != null">
            recordCount: {{ verifyResult.expected.recordCount.toLocaleString() }}
          </div>
        </div>
        <div class="rounded-lg bg-[var(--muted)] p-3 font-mono">
          <div class="mb-1 text-[11px] text-[var(--muted-foreground)]">实测值</div>
          <div
            :class="{
              'font-semibold text-[var(--destructive)]':
                verifyResult.expected.sizeBytes !== verifyResult.actual.sizeBytes,
            }"
          >
            sizeBytes: {{ verifyResult.actual.sizeBytes.toLocaleString() }}
          </div>
          <div
            class="break-all"
            :class="{
              'font-semibold text-[var(--destructive)]':
                verifyResult.expected.checksumValue.toLowerCase() !==
                verifyResult.actual.checksumValue.toLowerCase(),
            }"
          >
            sha256: {{ verifyResult.actual.checksumValue }}
          </div>
          <div
            v-if="verifyResult.actual.recordCount != null"
            :class="{
              'font-semibold text-[var(--destructive)]':
                verifyResult.expected.recordCount != null &&
                verifyResult.expected.recordCount !== verifyResult.actual.recordCount,
            }"
          >
            recordCount: {{ verifyResult.actual.recordCount.toLocaleString() }}
          </div>
        </div>
      </div>
    </section>

    <section
      v-if="generatedManifest"
      class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4"
    >
      <div class="mb-2 text-xs font-semibold text-[var(--foreground)]">已生成 Manifest 预览</div>
      <pre
        class="max-h-56 overflow-auto rounded-lg bg-[var(--muted)] p-3 font-mono text-xs leading-relaxed"
        >{{ JSON.stringify(generatedManifest, null, 2) }}</pre>
    </section>

    <section v-if="dirReport" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <UiBadge :tone="dirReport.allVerified ? 'success' : 'warning'">
            {{ dirReport.allVerified ? 'ALL_OF 全部就绪' : '存在未就绪/异常文件' }}
          </UiBadge>
          <span class="font-mono text-xs text-[var(--muted-foreground)]">
            {{ dirReport.directory }}
          </span>
        </div>
        <span class="font-mono text-xs tabular text-[var(--muted-foreground)]">
          通过 {{ dirReport.verifiedCount }} / 缺 .chk {{ dirReport.missingChkCount }} / 失败
          {{ dirReport.failedCount }}
        </span>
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
