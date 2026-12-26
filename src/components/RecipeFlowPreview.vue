<script setup lang="ts">
import { ArrowRight, CheckCircle2, FileText } from 'lucide-vue-next'

import type { RecipeRunReport, RecipeStep } from '@/types/toolkit'

defineProps<{
  steps: RecipeStep[]
  stepLabels: Record<RecipeStep['kind'], string>
  report: RecipeRunReport | null
}>()
</script>

<template>
  <div
    class="flex flex-wrap items-center gap-1.5 rounded-lg border border-[var(--border)]/70 bg-[var(--canvas)]/60 px-2.5 py-1.5"
  >
    <div
      class="inline-flex items-center gap-1 rounded-md border border-[var(--border)] bg-[var(--card)] px-2 py-1 text-[11px] font-medium text-[var(--foreground)]"
    >
      <FileText class="h-3 w-3 text-[var(--primary)]" />
      <span>输入文件</span>
    </div>

    <template v-for="(step, idx) in steps" :key="`${step.kind}-${idx}`">
      <ArrowRight class="h-3 w-3 shrink-0 text-[var(--muted-foreground)]/65" />
      <div
        class="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-medium transition"
        :class="
          report?.stepResults[idx]
            ? 'border-[var(--success)]/40 bg-[var(--success)]/10 text-[var(--success)]'
            : 'border-[var(--border)] bg-[var(--card)] text-[var(--foreground)]'
        "
      >
        <CheckCircle2 v-if="report?.stepResults[idx]" class="h-3 w-3 shrink-0" />
        <span
          v-else
          class="inline-flex h-4 w-4 items-center justify-center rounded-full bg-[var(--primary)]/14 font-mono text-[11px] text-[var(--primary)]"
        >
          {{ idx + 1 }}
        </span>
        <span>{{ stepLabels[step.kind].split('（')[0] }}</span>
      </div>
    </template>
  </div>
</template>
