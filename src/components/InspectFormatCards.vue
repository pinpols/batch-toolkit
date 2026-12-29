<script setup lang="ts">
import UiBadge from '@/components/ui/UiBadge.vue'
import { formatBytes } from '@/lib/format'
import type { GzipInspectReport, JsonlInspectReport } from '@/types/toolkit'

defineProps<{
  gzipReport: GzipInspectReport | null
  jsonlReport: JsonlInspectReport | null
}>()
</script>

<template>
  <section v-if="gzipReport" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
    <div class="mb-2 flex flex-wrap items-center gap-2 text-xs">
      <UiBadge :tone="gzipReport.healthy ? 'success' : 'destructive'">
        {{ gzipReport.healthy ? '.gz 直检健康' : '.gz 发现异常' }}
      </UiBadge>
      <span class="font-mono tabular text-[var(--muted-foreground)]">
        压缩 {{ formatBytes(gzipReport.compressedBytes) }} → 解压
        {{ formatBytes(gzipReport.uncompressedBytes) }} ·
        {{ gzipReport.lineCount.toLocaleString() }} 行
      </span>
    </div>
    <div class="ot-tile font-mono text-[11px] text-[var(--muted-foreground)]">
      <div class="break-all">压缩态 SHA-256: {{ gzipReport.compressedSha256 }}</div>
      <div class="break-all">解压态 SHA-256: {{ gzipReport.uncompressedSha256 }}</div>
    </div>
  </section>

  <section v-if="jsonlReport" class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
    <div class="mb-2 flex flex-wrap items-center gap-2 text-xs">
      <UiBadge :tone="jsonlReport.healthy ? 'success' : 'destructive'">
        {{ jsonlReport.healthy ? 'JSONL 健康' : `非法 ${jsonlReport.invalidLines} 行` }}
      </UiBadge>
      <span class="font-mono tabular text-[var(--muted-foreground)]">
        有效对象 {{ jsonlReport.validObjects.toLocaleString() }} 条 · 顶层字段
        {{ jsonlReport.keys.length }} 个
      </span>
    </div>
    <div class="flex flex-wrap gap-1.5">
      <UiBadge v-for="k in jsonlReport.keys" :key="k.key" tone="neutral">
        {{ k.key }} ({{ k.dominantType }} · {{ k.presentCount }})
      </UiBadge>
    </div>
  </section>
</template>
