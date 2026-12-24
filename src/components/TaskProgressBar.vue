<script setup lang="ts">
import { computed } from 'vue'
import { X } from 'lucide-vue-next'

import UiButton from '@/components/ui/UiButton.vue'
import { calcProgressPercent, formatBytes } from '@/lib/format'
import type { TaskProgress } from '@/types/toolkit'

const props = defineProps<{
  label: string
  progress: TaskProgress | null
}>()

const emit = defineEmits<{
  cancel: []
}>()

const percent = computed(() =>
  props.progress
    ? calcProgressPercent(props.progress.bytesProcessed, props.progress.totalBytes)
    : 0,
)
</script>

<template>
  <section class="rounded-xl border border-[var(--primary)]/30 bg-[var(--card)] p-3.5">
    <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
      <div class="flex items-center gap-2 font-medium text-[var(--foreground)]">
        <span>{{ label }}</span>
        <span v-if="progress" class="font-mono tabular text-[var(--primary)]">{{ percent }}%</span>
      </div>
      <div class="flex items-center gap-3">
        <span v-if="progress" class="font-mono tabular text-[11px] text-[var(--muted-foreground)]">
          {{ formatBytes(progress.bytesProcessed) }} / {{ formatBytes(progress.totalBytes) }} ·
          {{ progress.linesProcessed.toLocaleString() }} 行 · {{ progress.throughputMbS }} MB/s
        </span>
        <UiButton size="sm" variant="destructive" @click="emit('cancel')">
          <X class="h-3 w-3" /> 取消任务
        </UiButton>
      </div>
    </div>
    <div class="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-[var(--muted)]">
      <div
        class="h-full rounded-full bg-[var(--primary)] transition-[width] duration-150"
        :style="{ width: `${progress ? percent : 25}%` }"
      />
    </div>
  </section>
</template>
