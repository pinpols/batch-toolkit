<script setup lang="ts">
import { Sparkles } from 'lucide-vue-next'

import UiButton from '@/components/ui/UiButton.vue'

defineProps<{
  dragging?: boolean
  title?: string
  description?: string
}>()

const emit = defineEmits<{
  pickFile: []
  goMock: []
}>()
</script>

<template>
  <section
    class="group flex flex-1 cursor-pointer flex-col items-center justify-center rounded-xl border border-dashed px-6 py-10 text-center transition duration-150"
    :class="
      dragging
        ? 'border-[var(--primary)] bg-[var(--primary)]/8'
        : 'border-[var(--border)] bg-[var(--card)]/55 hover:border-[var(--primary)]/50 hover:bg-[var(--card)]/90'
    "
    @click="emit('pickFile')"
  >
    <img
      src="/icons/otter-empty.png"
      alt="OttoK 空态引导"
      class="h-24 w-24 rounded-2xl object-contain transition duration-200 group-hover:scale-[1.03]"
    />
    <h3 class="mt-3 text-sm font-semibold tracking-tight text-[var(--foreground)]">
      {{ dragging ? '松开鼠标即可打开文件' : title || '把文件拖到这里，或单击打开' }}
    </h3>
    <p class="mt-1.5 max-w-sm text-balance text-xs leading-relaxed text-[var(--muted-foreground)]">
      {{
        description ||
        '支持 10GB+ 超大 CSV、定长文本、.gz 压缩包与 .chk 校验文件，全程在本地处理、数据不上传。'
      }}
    </p>
    <div class="mt-4 flex flex-wrap items-center justify-center gap-2" @click.stop>
      <UiButton variant="secondary" size="sm" @click="emit('goMock')">
        <Sparkles class="h-3.5 w-3.5" /> 没有测试文件？先生成一份样本
      </UiButton>
    </div>
  </section>
</template>
