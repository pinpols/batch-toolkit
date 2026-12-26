<script setup lang="ts">
import { computed } from 'vue'
import { ChevronLeft, ChevronRight, FileCode2 } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import type { PlatformFileTemplateSummary } from '@/types/toolkit'

const props = defineProps<{
  items: PlatformFileTemplateSummary[]
  total: number
  pageNo: number
  pageSize: number
  hasMore: boolean
  loading: boolean
  keyword: string
}>()

const emit = defineEmits<{
  exportSchema: [tpl: PlatformFileTemplateSummary]
  pageChange: [pageNo: number]
}>()

const totalPages = computed(() => Math.max(1, Math.ceil(props.total / Math.max(1, props.pageSize))))
const canPrev = computed(() => props.pageNo > 1 && !props.loading)
const canNext = computed(() => (props.hasMore || props.pageNo < totalPages.value) && !props.loading)

function formatDelimiterLabel(raw: string): string {
  if (raw === '\t') return 'TAB'
  if (raw === ' ') return 'SPACE'
  return raw ? `"${raw}"` : '定长'
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col">
    <!-- 仅表格容器内部上下滚动，顶部工具栏与底部分页栏固定不动 -->
    <div class="flex min-h-0 flex-1 flex-col px-4 py-3">
      <div
        v-if="items.length === 0"
        class="flex flex-1 items-center justify-center rounded-xl border border-[var(--border)]/75 bg-[var(--canvas)]/45 py-12 text-xs text-[var(--muted-foreground)]"
      >
        {{
          loading
            ? '正在拉取平台文件模板…'
            : keyword.trim()
              ? `未找到匹配「${keyword.trim()}」的文件模板`
              : '当前租户暂无可用文件模板'
        }}
      </div>

      <div
        v-else
        class="min-h-0 flex-1 divide-y divide-[var(--border)]/65 overflow-y-auto rounded-xl border border-[var(--border)]/75 bg-[var(--canvas)]/45"
      >
        <div
          v-for="tpl in items"
          :key="tpl.id"
          class="group flex items-center justify-between gap-3 px-3.5 py-2.5 transition-colors hover:bg-[var(--muted)]/40"
        >
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2">
              <span
                class="truncate text-[13px] font-medium text-[var(--foreground)]"
                :title="tpl.templateName || tpl.templateCode"
              >
                {{ tpl.templateName || tpl.templateCode }}
              </span>
              <UiBadge tone="primary" class="shrink-0 whitespace-nowrap font-mono text-[10px]">
                {{ tpl.charset }} · {{ formatDelimiterLabel(tpl.delimiter) }}
              </UiBadge>
            </div>
            <div class="mt-1 flex items-center gap-2 text-[11px] text-[var(--muted-foreground)]">
              <span
                class="shrink-0 rounded bg-[var(--muted)]/75 px-1.5 py-0.5 font-mono text-[10px] text-[var(--foreground)]/80"
              >
                {{ tpl.templateCode }}
              </span>
              <span v-if="tpl.description" class="truncate" :title="tpl.description">
                {{ tpl.description }}
              </span>
            </div>
          </div>

          <button
            type="button"
            class="inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--primary)] focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 focus-visible:outline-none"
            title="导出本地契约 (.ottok-schema.json)"
            aria-label="导出本地契约"
            @click="emit('exportSchema', tpl)"
          >
            <FileCode2 class="h-4 w-4" />
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="total > 0"
      class="flex shrink-0 items-center justify-between border-t border-[var(--border)]/65 px-4 py-2.5 text-[11px] text-[var(--muted-foreground)]"
    >
      <span class="tabular font-mono">
        共 {{ total }} 条 · 第 {{ pageNo }} / {{ totalPages }} 页
      </span>
      <div v-if="totalPages > 1" class="flex items-center gap-1.5">
        <UiButton
          size="sm"
          variant="secondary"
          :disabled="!canPrev"
          @click="emit('pageChange', pageNo - 1)"
        >
          <ChevronLeft class="h-3.5 w-3.5" /> 上一页
        </UiButton>
        <UiButton
          size="sm"
          variant="secondary"
          :disabled="!canNext"
          @click="emit('pageChange', pageNo + 1)"
        >
          下一页 <ChevronRight class="h-3.5 w-3.5" />
        </UiButton>
      </div>
    </div>
  </div>
</template>
