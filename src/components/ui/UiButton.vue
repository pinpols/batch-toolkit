<script setup lang="ts">
import { computed } from 'vue'

import { cn } from '@/lib/utils'

const props = withDefaults(
  defineProps<{
    variant?: 'primary' | 'secondary' | 'ghost' | 'destructive'
    size?: 'sm' | 'md'
    disabled?: boolean
    type?: 'button' | 'submit' | 'reset'
  }>(),
  {
    variant: 'secondary',
    size: 'md',
    disabled: false,
    type: 'button',
  },
)

const classes = computed(() =>
  cn(
    'inline-flex h-8 min-w-7 cursor-pointer items-center justify-center gap-1.5 rounded-lg border text-xs font-medium transition active:scale-[0.98] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/40 disabled:pointer-events-none disabled:border-[var(--border)] disabled:bg-[var(--muted)]/40 disabled:text-[var(--muted-foreground)] disabled:opacity-55',
    props.size === 'sm' ? 'px-2.5' : 'px-3.5',
    props.variant === 'primary' &&
      'border-[var(--primary)]/45 bg-[var(--primary)]/14 text-[var(--primary)] hover:border-[var(--primary)]/65 hover:bg-[var(--primary)]/22',
    props.variant === 'secondary' &&
      'border-[var(--border)] bg-[var(--muted)]/55 text-[var(--foreground)]/90 hover:bg-[var(--muted)] hover:text-[var(--foreground)]',
    props.variant === 'ghost' &&
      'border-transparent text-[var(--muted-foreground)] hover:bg-[var(--muted)]/70 hover:text-[var(--foreground)]',
    props.variant === 'destructive' &&
      'border-[var(--destructive)]/45 bg-[var(--destructive)]/14 text-[var(--destructive)] hover:border-[var(--destructive)]/65 hover:bg-[var(--destructive)]/22',
  ),
)
</script>

<template>
  <button :type="type" :disabled="disabled" :class="classes">
    <slot />
  </button>
</template>
