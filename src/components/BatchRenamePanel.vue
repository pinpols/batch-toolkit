<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { AlertTriangle, Check, Eye, FolderOpen, FolderPen, Play, Undo2 } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { pickLocalDirectory } from '@/lib/ipc'
import {
  executeBatchRename,
  getLastRenameJournal,
  previewBatchRename,
  undoBatchRename,
} from '@/lib/ipcOps'
import type {
  BatchRenameOptions,
  BatchRenamePreviewReport,
  RenameCaseMode,
  RenameJournalEntry,
} from '@/types/ops'

const props = defineProps<{
  droppedDir?: string
}>()

const emit = defineEmits<{
  notify: [kind: 'info' | 'error', message: string]
}>()

const targetDir = ref('')
const extensionsText = ref('')
const recursive = ref(false)
const template = ref('')
const find = ref('')
const replace = ref('')
const useRegex = ref(false)
const prefix = ref('')
const suffix = ref('')
const caseMode = ref<RenameCaseMode>('KEEP')
const seqStart = ref(1)
const dateLabel = ref('')

const previewLoading = ref(false)
const mutating = ref(false)
const loading = computed(() => previewLoading.value || mutating.value)
const preview = ref<BatchRenamePreviewReport | null>(null)
const previewSnapshot = ref<{
  key: string
  dir: string
  options: BatchRenameOptions
} | null>(null)
const lastJournal = ref<RenameJournalEntry[]>([])
let previewTimer: number | null = null
let previewRequestSeq = 0

function buildRenameSnapshotKey(dir: string, options: BatchRenameOptions): string {
  return JSON.stringify({ dir, options })
}

function clearPendingPreviewTimer() {
  if (previewTimer !== null) {
    window.clearTimeout(previewTimer)
    previewTimer = null
  }
}

function invalidatePreview() {
  previewRequestSeq += 1
  previewLoading.value = false
  preview.value = null
  previewSnapshot.value = null
}

const currentRulesKey = computed(() => JSON.stringify(buildOptions()))
const currentSnapshotKey = computed(() =>
  targetDir.value ? buildRenameSnapshotKey(targetDir.value, buildOptions()) : '',
)

const isPreviewValid = computed(() =>
  Boolean(
    preview.value &&
    previewSnapshot.value &&
    currentSnapshotKey.value &&
    previewSnapshot.value.key === currentSnapshotKey.value,
  ),
)

// 目录切换立即作废旧预览并立刻刷新；仅规则变化时立即作废旧预览并防抖刷新，防止误执行未确认规则
watch(
  [targetDir, currentRulesKey],
  ([nextDir], [prevDir] = ['', '']) => {
    invalidatePreview()
    clearPendingPreviewTimer()
    if (!nextDir) return
    if (nextDir !== prevDir) {
      void runPreview()
      return
    }
    previewTimer = window.setTimeout(() => {
      previewTimer = null
      void runPreview()
    }, 260)
  },
  { flush: 'sync' },
)

onMounted(async () => {
  try {
    const saved = await getLastRenameJournal()
    if (saved.length > 0) {
      lastJournal.value = saved
    }
  } catch {
    // 浏览器预览环境无 Tauri 后端时静默跳过
  }
})

onUnmounted(() => {
  clearPendingPreviewTimer()
  previewRequestSeq += 1
})

function buildOptions(): BatchRenameOptions {
  const extensions = extensionsText.value
    .split(/[,，\s]+/)
    .map((s) => s.trim())
    .filter(Boolean)
  return {
    extensions,
    recursive: recursive.value,
    find: find.value,
    replace: replace.value,
    useRegex: useRegex.value,
    template: template.value,
    prefix: prefix.value,
    suffix: suffix.value,
    caseMode: caseMode.value,
    seqStart: Math.max(0, seqStart.value),
    dateLabel: dateLabel.value.trim(),
  }
}

function appendToken(token: string) {
  template.value += token
}

watch(
  () => props.droppedDir,
  (dir) => {
    if (dir && dir !== targetDir.value) {
      targetDir.value = dir
    }
  },
  { immediate: true },
)

async function chooseDir() {
  const picked = await pickLocalDirectory()
  if (!picked) return
  if (picked !== targetDir.value) {
    targetDir.value = picked
  } else {
    await runPreview()
  }
}

async function runPreview() {
  clearPendingPreviewTimer()
  const dir = targetDir.value
  if (!dir) {
    invalidatePreview()
    return
  }
  const options = buildOptions()
  const key = buildRenameSnapshotKey(dir, options)
  const seq = ++previewRequestSeq
  preview.value = null
  previewSnapshot.value = null
  previewLoading.value = true
  try {
    const res = await previewBatchRename(dir, options)
    if (seq !== previewRequestSeq || currentSnapshotKey.value !== key) return
    preview.value = res
    previewSnapshot.value = { key, dir, options }
  } catch (e) {
    if (seq !== previewRequestSeq) return
    preview.value = null
    previewSnapshot.value = null
    emit('notify', 'error', String(e))
  } finally {
    if (seq === previewRequestSeq) {
      previewLoading.value = false
    }
  }
}

async function runExecute() {
  if (
    loading.value ||
    !isPreviewValid.value ||
    !preview.value ||
    !previewSnapshot.value ||
    preview.value.changedFiles === 0 ||
    preview.value.conflictCount > 0
  ) {
    return
  }
  clearPendingPreviewTimer()
  const snapshot = previewSnapshot.value
  mutating.value = true
  try {
    const res = await executeBatchRename(snapshot.dir, snapshot.options)
    lastJournal.value = res.journal
    invalidatePreview()
    emit(
      'notify',
      'info',
      `批量重命名完成：成功 ${res.renamedCount} 个，未变更跳过 ${res.skippedCount} 个（支持一键撤销）`,
    )
    await runPreview()
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    mutating.value = false
  }
}

async function runUndo() {
  if (mutating.value || lastJournal.value.length === 0) return
  mutating.value = true
  try {
    const res = await undoBatchRename(lastJournal.value)
    lastJournal.value = []
    emit('notify', 'info', `已安全回滚 ${res.renamedCount} 个文件名`)
    if (targetDir.value) {
      await runPreview()
    }
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    mutating.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="ot-card flex flex-wrap items-center justify-between gap-3 px-4 py-3">
      <div class="flex items-center gap-2.5">
        <span
          class="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-[var(--primary)]/14 text-[var(--primary)]"
        >
          <FolderPen class="h-4 w-4" />
        </span>
        <div>
          <h2 class="text-[14px] font-semibold">批量重命名</h2>
          <p class="text-[11px] text-[var(--muted-foreground)]">
            实时预览变更与冲突拦截，支持一键撤销
          </p>
        </div>
      </div>

      <div class="flex items-center gap-2">
        <UiButton
          :variant="targetDir ? 'secondary' : 'primary'"
          size="sm"
          :disabled="loading"
          @click="chooseDir"
        >
          <FolderOpen class="h-3.5 w-3.5" />
          {{ targetDir ? '切换目录' : '选择目录' }}
        </UiButton>
        <UiButton
          v-if="lastJournal.length > 0"
          variant="secondary"
          size="sm"
          :disabled="loading"
          @click="runUndo"
        >
          <Undo2 class="h-3.5 w-3.5" />
          撤销上次（{{ lastJournal.length }}）
        </UiButton>
      </div>
    </div>

    <!-- 规则配置区 -->
    <section class="ot-card flex flex-col gap-3 p-4 text-[12px]">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span
          v-if="targetDir"
          class="truncate font-mono text-[11px] text-[var(--muted-foreground)]"
          :title="targetDir"
        >
          {{ targetDir }}
        </span>
        <span v-else class="text-[11px] text-[var(--muted-foreground)]">规则配置</span>
        <div class="flex items-center gap-3">
          <label class="flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <span>扩展名过滤</span>
            <input
              v-model="extensionsText"
              type="text"
              placeholder="如 csv,txt（留空=全部）"
              class="ot-input h-7 w-40 font-mono text-[11px]"
            />
          </label>
          <label class="flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <input v-model="recursive" type="checkbox" class="accent-[var(--primary)]" />
            <span>含子目录</span>
          </label>
        </div>
      </div>

      <div class="grid grid-cols-1 items-end gap-3 @2xl:grid-cols-3">
        <div class="flex flex-col gap-1 sm:col-span-2">
          <div class="flex min-h-6 items-center justify-between gap-2">
            <label for="rename-template-input" class="text-[var(--muted-foreground)]">
              整名模板（留空则走下方查找替换 / 前后缀）
            </label>
            <div class="flex items-center gap-1">
              <button
                v-for="tk in ['{name}', '{date}', '{seq:03}', '{ext}']"
                :key="tk"
                type="button"
                class="min-h-6 cursor-pointer rounded-md bg-[var(--muted)] px-2 py-0.5 font-mono text-[11px] text-[var(--foreground)] transition hover:bg-[var(--primary)]/15 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                @click="appendToken(tk)"
              >
                {{ tk }}
              </button>
            </div>
          </div>
          <input
            id="rename-template-input"
            v-model="template"
            type="text"
            placeholder="例如 PAY_{date}_{seq:03}"
            class="ot-input font-mono"
          />
        </div>

        <div class="grid grid-cols-2 items-end gap-2">
          <label class="flex flex-col gap-1">
            <span class="flex min-h-6 items-center text-[var(--muted-foreground)]">起始序号</span>
            <input
              v-model.number="seqStart"
              type="number"
              min="0"
              class="ot-input font-mono tabular"
            />
          </label>
          <label class="flex flex-col gap-1">
            <span class="flex min-h-6 items-center text-[var(--muted-foreground)]">大小写</span>
            <select v-model="caseMode" class="ot-select">
              <option value="KEEP">保持原样</option>
              <option value="LOWER">全小写</option>
              <option value="UPPER">全大写</option>
            </select>
          </label>
        </div>

        <label class="flex flex-col gap-1">
          <span class="text-[var(--muted-foreground)]">查找文本 / 正则</span>
          <input v-model="find" type="text" placeholder="待替换片段" class="ot-input font-mono" />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-[var(--muted-foreground)]">替换为</span>
          <input v-model="replace" type="text" placeholder="新片段" class="ot-input font-mono" />
        </label>
        <div class="grid grid-cols-2 gap-2">
          <label class="flex flex-col gap-1">
            <span class="text-[var(--muted-foreground)]">前缀</span>
            <input v-model="prefix" type="text" class="ot-input font-mono" />
          </label>
          <label class="flex flex-col gap-1">
            <span class="text-[var(--muted-foreground)]">后缀</span>
            <input v-model="suffix" type="text" class="ot-input font-mono" />
          </label>
        </div>
      </div>

      <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
        <div class="flex items-center gap-4">
          <label class="flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <input v-model="useRegex" type="checkbox" class="accent-[var(--primary)]" />
            <span>启用正则替换</span>
          </label>
          <label class="flex items-center gap-1.5 text-[var(--muted-foreground)]">
            <span>自定义 {{ '{date}' }}</span>
            <input
              v-model="dateLabel"
              type="text"
              placeholder="默认今日 YYYYMMDD"
              class="ot-input h-7 w-36 font-mono text-[11px]"
            />
          </label>
        </div>

        <div class="flex items-center gap-2">
          <UiButton
            variant="secondary"
            size="sm"
            :disabled="!targetDir || loading"
            @click="runPreview"
          >
            <Eye class="h-3.5 w-3.5" />
            生成预览（Dry-Run）
          </UiButton>
          <UiButton
            variant="primary"
            size="sm"
            :disabled="
              !targetDir ||
              loading ||
              !isPreviewValid ||
              !preview ||
              preview.changedFiles === 0 ||
              preview.conflictCount > 0
            "
            @click="runExecute"
          >
            <Play class="h-3.5 w-3.5" />
            执行重命名（{{ isPreviewValid ? (preview?.changedFiles ?? 0) : 0 }}）
          </UiButton>
        </div>
      </div>
    </section>

    <!-- 未选择目录时的精简空态（目录选择统一收敛在顶部） -->
    <section
      v-if="!targetDir"
      class="ot-card flex flex-col items-center justify-center gap-1.5 px-6 py-10 text-center"
    >
      <span
        class="inline-flex h-10 w-10 items-center justify-center rounded-xl bg-[var(--muted)] text-[var(--muted-foreground)]"
      >
        <FolderOpen class="h-5 w-5" />
      </span>
      <div class="mt-1 text-[13px] font-medium text-[var(--foreground)]">尚未选择目录</div>
      <p class="max-w-sm text-[12px] text-[var(--muted-foreground)]">
        在右上角选择目录后，将自动生成重命名预览
      </p>
    </section>

    <!-- 预览结果表（仅展示与当前目录和规则快照匹配的已确认预览） -->
    <section v-if="preview && isPreviewValid" class="ot-card flex flex-col gap-2.5 p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 text-[12px]">
          <span class="font-semibold">重命名预览</span>
          <UiBadge tone="neutral">共 {{ preview.totalFiles }} 个文件</UiBadge>
          <UiBadge tone="primary">将变更 {{ preview.changedFiles }} 个</UiBadge>
          <UiBadge v-if="preview.conflictCount > 0" tone="destructive">
            冲突 {{ preview.conflictCount }} 个（已禁止执行）
          </UiBadge>
        </div>
      </div>

      <div class="max-h-80 overflow-auto rounded-lg border border-[var(--border)]">
        <table class="w-full border-collapse text-left text-[12px]">
          <thead class="sticky top-0 bg-[var(--muted)] text-[11px] text-[var(--muted-foreground)]">
            <tr>
              <th class="px-3 py-1.5 font-medium">原文件名</th>
              <th class="px-3 py-1.5 font-medium">目标文件名</th>
              <th class="w-36 px-3 py-1.5 font-medium">状态</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="item in preview.items"
              :key="item.oldPath"
              class="border-t border-[var(--border)]/60"
              :class="item.conflict ? 'bg-[var(--destructive)]/8' : ''"
            >
              <td class="px-3 py-1.5 font-mono text-[var(--muted-foreground)]">
                {{ item.oldName }}
              </td>
              <td
                class="px-3 py-1.5 font-mono"
                :class="
                  item.changed
                    ? 'font-medium text-[var(--foreground)]'
                    : 'text-[var(--muted-foreground)]'
                "
              >
                {{ item.newName }}
              </td>
              <td class="px-3 py-1.5 text-[11px]">
                <span
                  v-if="item.conflict"
                  class="inline-flex items-center gap-1 text-[var(--destructive)]"
                >
                  <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
                  {{ item.conflict }}
                </span>
                <span
                  v-else-if="item.changed"
                  class="inline-flex items-center gap-1 text-[var(--success)]"
                >
                  <Check class="h-3.5 w-3.5 shrink-0" />
                  待重命名
                </span>
                <span v-else class="text-[var(--muted-foreground)]">未变化</span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>
