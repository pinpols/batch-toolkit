<script setup lang="ts" generic="T extends string">
export interface UiTabItem<K extends string = string> {
  id: K
  label: string
}

defineProps<{
  modelValue: T
  items: readonly UiTabItem<T>[]
}>()

const emit = defineEmits<{
  'update:modelValue': [value: T]
}>()
</script>

<template>
  <div
    role="tablist"
    class="inline-flex w-fit flex-wrap items-center gap-0.5 rounded-lg bg-[var(--muted)] p-0.5 text-xs"
  >
    <button
      v-for="item in items"
      :key="item.id"
      type="button"
      role="tab"
      :aria-selected="modelValue === item.id"
      class="inline-flex h-7 cursor-pointer items-center rounded-md px-3 text-xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
      :class="
        modelValue === item.id
          ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-2xs'
          : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
      "
      @click="emit('update:modelValue', item.id)"
    >
      {{ item.label }}
    </button>
  </div>
</template>
