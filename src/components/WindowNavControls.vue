<script setup lang="ts">
import { ChevronLeft, ChevronRight, PanelLeft, Search } from 'lucide-vue-next'

defineProps<{
  sidebarOpen: boolean
  canGoBack: boolean
  canGoForward: boolean
}>()

const emit = defineEmits<{
  toggleSidebar: []
  goBack: []
  goForward: []
  openPalette: []
}>()
</script>

<template>
  <!-- 常驻顶栏导航组：侧栏折叠 + 后退/前进 + 命令搜索，固定在红绿灯右侧 82px、中轴 24px，展开/收起永不卸载或位移 -->
  <div class="absolute left-[82px] top-[10px] z-20 flex items-center gap-0.5">
    <button
      type="button"
      class="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
      :data-tip="sidebarOpen ? '收起侧栏 ⌘\\' : '展开侧栏 ⌘\\'"
      :aria-label="sidebarOpen ? '收起侧栏' : '展开侧栏'"
      @click="emit('toggleSidebar')"
    >
      <PanelLeft class="h-[15px] w-[15px]" :stroke-width="1.5" />
    </button>
    <button
      type="button"
      :disabled="!canGoBack"
      class="ot-tip inline-flex h-7 w-6 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] disabled:pointer-events-none disabled:opacity-35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
      :data-tip="canGoBack ? '后退' : undefined"
      aria-label="后退"
      @click="emit('goBack')"
    >
      <ChevronLeft class="h-[15px] w-[15px]" :stroke-width="1.6" />
    </button>
    <button
      type="button"
      :disabled="!canGoForward"
      class="ot-tip inline-flex h-7 w-6 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] disabled:pointer-events-none disabled:opacity-35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
      :data-tip="canGoForward ? '前进' : undefined"
      aria-label="前进"
      @click="emit('goForward')"
    >
      <ChevronRight class="h-[15px] w-[15px]" :stroke-width="1.6" />
    </button>
    <button
      type="button"
      class="ot-tip ml-0.5 inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
      data-tip="命令面板 ⌘K"
      aria-label="命令面板"
      @click="emit('openPalette')"
    >
      <Search class="h-[15px] w-[15px]" :stroke-width="1.5" />
    </button>
  </div>
</template>
