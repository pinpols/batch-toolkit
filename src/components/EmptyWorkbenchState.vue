<script setup lang="ts">
import { FolderOpen, Sparkles } from 'lucide-vue-next'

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
    <h3 class="mt-3 text-sm font-semibold text-[var(--foreground)]">
      {{ dragging ? '松开鼠标即可立即嗅探文件' : title || '单击此处或拖入本地批处理大文件' }}
    </h3>
    <p class="mt-1 max-w-md text-xs leading-relaxed text-[var(--muted-foreground)]">
      {{
        description ||
        '支持 10GB+ CSV / 分隔符 / 定长文件与 .chk 伴随清单，纯本地流式处理、数据不出本机。选中后自动嗅探格式与配对 .chk。'
      }}
    </p>
    <div class="mt-4 flex flex-wrap items-center justify-center gap-2.5" @click.stop>
      <UiButton variant="primary" @click="emit('pickFile')">
        <FolderOpen class="h-3.5 w-3.5" /> 选择本地文件
      </UiButton>
      <UiButton variant="secondary" @click="emit('goMock')">
        <Sparkles class="h-3.5 w-3.5" /> 生成仿真测试文件
      </UiButton>
    </div>
  </section>
</template>
