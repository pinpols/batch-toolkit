<script setup lang="ts">
import { ref } from 'vue'
import { Download, FolderOpen, GitCompareArrows } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { formatDuration } from '@/lib/format'
import { createTaskId, pickLocalFile, pickSavePath, reconcileFiles } from '@/lib/ipc'
import type { ReconcileReport, TaskProgress } from '@/types/toolkit'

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

const rightPath = ref('')
const keyColumn = ref('0')
const skipHeader = ref(true)
const report = ref<ReconcileReport | null>(null)

function diffKindLabel(kind: string): string {
  if (kind === 'VALUE_MISMATCH') return '内容不一致'
  if (kind === 'LEFT_ONLY') return '仅左侧存在'
  return '仅右侧存在'
}

async function pickRightFile() {
  const selected = await pickLocalFile()
  if (selected) rightPath.value = selected
}

async function runReconcile(withExport = false) {
  if (!props.filePath || !rightPath.value.trim() || props.busy) return
  let exportDiffPath: string | null = null
  if (withExport) {
    exportDiffPath = await pickSavePath('reconcile-diff.csv')
    if (!exportDiffPath) return
  }
  const taskId = createTaskId('reconcile')
  emit('taskStart', taskId, '正在流式执行双文件离线对账…')
  try {
    const col = keyColumn.value.trim() ? Number(keyColumn.value.trim()) : null
    report.value = await reconcileFiles(
      taskId,
      props.filePath,
      rightPath.value.trim(),
      {
        delimiter: props.delimiter ? props.delimiter[0] : ',',
        csvQuoted: true,
        keyColumn: col !== null && col >= 0 ? col : null,
        skipHeader: skipHeader.value,
        maxDiffs: 100,
        maxKeys: null,
        exportDiffPath,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      report.value.identical ? 'info' : 'error',
      report.value.identical
        ? `对账完全一致（${report.value.matchedCount.toLocaleString()} 条，耗时 ${formatDuration(report.value.elapsedMs)}）`
        : `发现差异：左多 ${report.value.leftOnlyCount} / 右多 ${report.value.rightOnlyCount} / 内容不符 ${report.value.mismatchCount}`,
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
      <div class="flex flex-wrap items-end gap-3">
        <label class="flex min-w-60 flex-1 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>右侧对比文件（左侧默认使用当前已选文件）</span>
          <div class="flex gap-2">
            <input
              v-model="rightPath"
              class="flex-1 rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
              placeholder="选择或粘贴右侧文件绝对路径"
            />
            <UiButton size="sm" @click="pickRightFile">
              <FolderOpen class="h-3.5 w-3.5" /> 选择
            </UiButton>
          </div>
        </label>
        <label class="flex w-28 flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>主键列（0 起）</span>
          <input
            v-model="keyColumn"
            class="rounded-lg border border-[var(--border)] bg-transparent px-2.5 py-1.5 font-mono text-xs text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            placeholder="留空整行比"
          />
        </label>
        <label class="inline-flex h-8 cursor-pointer items-center gap-1.5 text-xs">
          <input v-model="skipHeader" type="checkbox" class="accent-[var(--primary)]" />
          <span>跳过首行表头</span>
        </label>
        <UiButton
          variant="primary"
          size="sm"
          class="w-24 shrink-0 whitespace-nowrap"
          :disabled="busy || !filePath || !rightPath.trim()"
          @click="runReconcile(false)"
        >
          <GitCompareArrows class="h-3.5 w-3.5" /> 开始对账
        </UiButton>
        <UiButton
          size="sm"
          class="w-24 shrink-0 whitespace-nowrap"
          :disabled="busy || !filePath || !rightPath.trim()"
          @click="runReconcile(true)"
        >
          <Download class="h-3.5 w-3.5" /> 导出差异
        </UiButton>
      </div>
    </section>

    <section v-if="report" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <div class="rounded-lg bg-[var(--muted)] p-3">
          <div class="text-[11px] text-[var(--muted-foreground)]">完全一致</div>
          <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--success)]">
            {{ report.matchedCount.toLocaleString() }}
          </div>
        </div>
        <div class="rounded-lg bg-[var(--muted)] p-3">
          <div class="text-[11px] text-[var(--muted-foreground)]">仅左侧存在</div>
          <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--warning)]">
            {{ report.leftOnlyCount.toLocaleString() }}
          </div>
        </div>
        <div class="rounded-lg bg-[var(--muted)] p-3">
          <div class="text-[11px] text-[var(--muted-foreground)]">仅右侧存在</div>
          <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--warning)]">
            {{ report.rightOnlyCount.toLocaleString() }}
          </div>
        </div>
        <div class="rounded-lg bg-[var(--muted)] p-3">
          <div class="text-[11px] text-[var(--muted-foreground)]">同键内容差异</div>
          <div class="mt-1 font-mono text-base font-semibold tabular text-[var(--destructive)]">
            {{ report.mismatchCount.toLocaleString() }}
          </div>
        </div>
      </div>

      <div v-if="report.diffs.length > 0" class="mt-3 overflow-x-auto">
        <table class="w-full border-collapse text-left text-xs">
          <thead>
            <tr class="border-b border-[var(--border)] text-[var(--muted-foreground)]">
              <th class="py-2 pr-3 font-medium">差异类型</th>
              <th class="py-2 pr-3 font-medium">主键</th>
              <th class="py-2 pr-3 font-medium">左行 / 右行</th>
              <th class="py-2 font-medium">说明</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="(item, idx) in report.diffs"
              :key="`${item.key}-${idx}`"
              class="border-b border-[var(--border)]/60"
            >
              <td class="py-1.5 pr-3">
                <UiBadge
                  :tone="item.kind === 'VALUE_MISMATCH' ? 'destructive' : 'warning'"
                  :title="item.kind"
                >
                  {{ diffKindLabel(item.kind) }}
                </UiBadge>
              </td>
              <td class="py-1.5 pr-3 font-mono">{{ item.key }}</td>
              <td class="py-1.5 pr-3 font-mono tabular">
                {{ item.leftLine ?? '-' }} / {{ item.rightLine ?? '-' }}
              </td>
              <td class="py-1.5">{{ item.detail }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>
