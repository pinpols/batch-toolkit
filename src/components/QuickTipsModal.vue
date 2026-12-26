<script setup lang="ts">
import { ref } from 'vue'
import { Check, Copy, HelpCircle, Terminal, X } from 'lucide-vue-next'

import UiButton from '@/components/ui/UiButton.vue'

defineProps<{
  open: boolean
}>()

const emit = defineEmits<{
  close: []
}>()

const copiedId = ref<string | null>(null)

interface CopyCommandItem {
  id: string
  label: string
  command: string
}

const COMMANDS: CopyCommandItem[] = [
  {
    id: 'mac-xattr',
    label: 'macOS 首次打开解除隔离提示',
    command: 'xattr -cr /Applications/OttoK.app',
  },
  {
    id: 'win-install',
    label: 'Windows 一键自动选盘安装（有 D 装 D，无 D 装 C）',
    command:
      '$dir = if (Test-Path "D:\\") { "D:\\OttoK" } else { "C:\\OttoK" }; Start-Process .\\OttoK_*_x64-setup.exe -ArgumentList "/S /D=$dir" -Wait',
  },
  {
    id: 'cli-inspect',
    label: '命令行快速体检大文件',
    command: 'ottok inspect ./orders.csv --delimiter ,',
  },
  {
    id: 'cli-chk',
    label: '命令行生成 / 核验 .chk 校验清单',
    command: 'ottok chk-gen ./orders.csv && ottok chk-verify ./orders.csv',
  },
  {
    id: 'cli-log',
    label: '命令行诊断大日志与时间窗二分切片',
    command:
      'ottok log-analyze ./app.log && ottok log-slice ./app.log -o ./slice.log --start "2026-12-26 02:10:00" --end "2026-12-26 02:15:00"',
  },
]

const SHORTCUTS = [
  { key: '⌘K', label: '快速搜索功能与最近文件' },
  { key: '⌘O', label: '打开本地文件' },
  { key: '⌘1 ~ ⌘9', label: '切换 9 大功能模块' },
  { key: '⌘,', label: '打开偏好设置与系统维护' },
  { key: '⌘\\', label: '收起 / 展开左侧导航栏' },
  { key: '⌘⇧D', label: '切换明亮 / 暗黑模式' },
]

async function copyCmd(item: CopyCommandItem) {
  try {
    await navigator.clipboard.writeText(item.command)
    copiedId.value = item.id
    window.setTimeout(() => {
      if (copiedId.value === item.id) copiedId.value = null
    }, 1500)
  } catch {
    // 剪贴板不可用时静默忽略
  }
}
</script>

<template>
  <Transition name="overlay-fade">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4 backdrop-blur-[2px]"
      @mousedown.self="emit('close')"
    >
      <div
        class="flex max-h-[85vh] w-full max-w-lg flex-col overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--card)] shadow-2xl"
      >
        <div class="flex items-center justify-between border-b border-[var(--border)]/70 px-4 py-3">
          <div class="flex items-center gap-2 text-[13px] font-semibold text-[var(--foreground)]">
            <HelpCircle class="h-4 w-4 text-[var(--primary)]" />
            <span>快捷键与常用命令速查</span>
          </div>
          <button
            type="button"
            class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            aria-label="关闭速查"
            @click="emit('close')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <div class="flex flex-col gap-4 overflow-y-auto p-4">
          <div>
            <div class="mb-2 text-[11px] font-semibold text-[var(--muted-foreground)]">
              常用快捷键
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div
                v-for="s in SHORTCUTS"
                :key="s.key"
                class="ot-tile flex items-center justify-between gap-2 !py-1.5 text-xs"
              >
                <span class="text-[var(--foreground)]/85">{{ s.label }}</span>
                <kbd
                  class="rounded border border-[var(--border)] bg-[var(--muted)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--muted-foreground)]"
                >
                  {{ s.key }}
                </kbd>
              </div>
            </div>
          </div>

          <div>
            <div
              class="mb-2 flex items-center gap-1.5 text-[11px] font-semibold text-[var(--muted-foreground)]"
            >
              <Terminal class="h-3.5 w-3.5" />
              <span>一键复制常用命令（含首次打开提示）</span>
            </div>
            <div class="flex flex-col gap-2">
              <div
                v-for="item in COMMANDS"
                :key="item.id"
                class="ot-tile flex items-center justify-between gap-3 !py-2"
              >
                <div class="min-w-0 flex-1">
                  <div class="text-[11px] text-[var(--muted-foreground)]">{{ item.label }}</div>
                  <code
                    class="mt-0.5 block truncate font-mono text-[11px] text-[var(--foreground)]"
                  >
                    {{ item.command }}
                  </code>
                </div>
                <UiButton size="sm" class="shrink-0 whitespace-nowrap" @click="copyCmd(item)">
                  <Check v-if="copiedId === item.id" class="h-3.5 w-3.5 text-[var(--success)]" />
                  <Copy v-else class="h-3.5 w-3.5" />
                  {{ copiedId === item.id ? '已复制' : '复制' }}
                </UiButton>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>
