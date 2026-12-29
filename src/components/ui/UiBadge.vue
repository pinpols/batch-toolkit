<script setup lang="ts">
import { computed } from 'vue'

import { cn } from '@/lib/utils'

const props = withDefaults(
  defineProps<{
    tone?: 'neutral' | 'primary' | 'success' | 'warning' | 'destructive'
  }>(),
  {
    tone: 'neutral',
  },
)

const classes = computed(() =>
  cn(
    'inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md px-2 py-0.5 text-[11px] font-medium',
    props.tone === 'neutral' && 'bg-[var(--muted)] text-[var(--muted-foreground)]',
    props.tone === 'primary' && 'bg-[var(--primary)]/12 text-[var(--primary)]',
    props.tone === 'success' && 'bg-[var(--success)]/12 text-[var(--success)]',
    props.tone === 'warning' && 'bg-[var(--warning)]/14 text-[var(--warning)]',
    props.tone === 'destructive' && 'bg-[var(--destructive)]/12 text-[var(--destructive)]',
  ),
)
</script>

<template>
  <span :class="classes">
    <slot />
  </span>
</template>
