<script setup lang="ts">
import { ref, watch } from 'vue'
import { Check, Copy, Download, HelpCircle, Terminal, Trash2, X } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { getCliInstallStatus, installCli, uninstallCli } from '@/lib/ipc'
import type { CliInstallStatus } from '@/types/toolkit'

const props = defineProps<{
  open: boolean
}>()

const emit = defineEmits<{
  close: []
}>()

const copiedId = ref<string | null>(null)
const cliStatus = ref<CliInstallStatus | null>(null)
const cliBusy = ref(false)
const cliFeedback = ref<{ kind: 'info' | 'error'; text: string } | null>(null)

async function refreshCliStatus() {
  try {
    cliStatus.value = await getCliInstallStatus()
  } catch {
    cliStatus.value = null
  }
}

async function handleInstallCli() {
  if (cliBusy.value) return
  cliBusy.value = true
  cliFeedback.value = null
  try {
    const res = await installCli()
    cliFeedback.value = { kind: 'info', text: res.message }
    await refreshCliStatus()
  } catch (e) {
    cliFeedback.value = { kind: 'error', text: String(e) }
  } finally {
    cliBusy.value = false
  }
}

async function handleUninstallCli() {
  if (cliBusy.value) return
  cliBusy.value = true
  cliFeedback.value = null
  try {
    const res = await uninstallCli()
    cliFeedback.value = { kind: 'info', text: res.message }
    await refreshCliStatus()
  } catch (e) {
    cliFeedback.value = { kind: 'error', text: String(e) }
  } finally {
    cliBusy.value = false
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      cliFeedback.value = null
      void refreshCliStatus()
    }
  },
)

const COPYABLE_COMMANDS = [
  {
    id: 'macos-open',
    title: 'macOS 首次打开解除隔离提示',
    cmd: 'xattr -cr /Applications/OttoK.app',
  },
  {
    id: 'win-install',
    title: 'Windows 一键自动选盘安装（有 D 装 D，无 D 装 C）',
    cmd: '$dir = if (Test-Path "D:\\") { "D:\\OttoK" } else { "C:\\OttoK" }; Start-Process .\\OttoK_*_x64-setup.exe -ArgumentList "/S /D=$dir" -Wait',
  },
  {
    id: 'cli-inspect',
    title: '命令行快速体检大文件',
    cmd: 'ottok inspect ./orders.csv --delimiter ,',
  },
  {
    id: 'cli-chk',
    title: '命令行生成 / 核验 .chk 校验清单',
    cmd: 'ottok chk-gen ./orders.csv && ottok chk-verify ./orders.csv',
  },
  {
    id: 'cli-recipe',
    title: '命令行复跑离线自动流程',
    cmd: 'ottok run-recipe ./raw.csv --recipe ./pipeline.ottok-recipe.json --output-dir ./out',
  },
]

const SHORTCUTS = [
  { key: '⌘K', label: '快速搜索功能与最近文件' },
  { key: '⌘O', label: '打开本地文件' },
  { key: '⌘1 ~ ⌘7', label: '切换 7 大功能模块' },
  { key: '⌘\\', label: '收起 / 展开左侧导航栏' },
  { key: '⌘⇧D', label: '切换明亮 / 暗黑模式' },
]

async function copyCmd(id: string, cmd: string) {
  try {
    await navigator.clipboard.writeText(cmd)
    copiedId.value = id
    window.setTimeout(() => {
      if (copiedId.value === id) copiedId.value = null
    }, 1500)
  } catch {
    // 忽略受限环境剪贴板异常
  }
}
</script>

<template>
  <Transition name="overlay-fade">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/35 px-4 backdrop-blur-xs"
      @mousedown.self="emit('close')"
    >
      <div
        class="max-h-[85vh] w-full max-w-lg overflow-y-auto rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl"
      >
        <div
          class="flex items-center justify-between border-b border-[var(--border)] px-4 py-3 text-xs"
        >
          <div class="flex items-center gap-2 font-semibold text-[var(--foreground)]">
            <HelpCircle class="h-4 w-4 text-[var(--primary)]" />
            <span>使用提示与命令行安装</span>
          </div>
          <button
            type="button"
            class="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
            aria-label="关闭提示"
            @click="emit('close')"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>

        <div class="flex flex-col gap-4 p-4">
          <!-- 可选：在界面一键安装/卸载 ottok 命令行并自动配置当前用户 PATH -->
          <div class="ot-tile flex flex-col gap-2.5">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 text-xs font-medium text-[var(--foreground)]">
                <Terminal class="h-3.5 w-3.5 text-[var(--primary)]" />
                <span>命令行工具 ottok（可选安装）</span>
                <UiBadge v-if="cliStatus" :tone="cliStatus.installed ? 'success' : 'neutral'">
                  {{ cliStatus.installed ? '已安装' : '未安装' }}
                </UiBadge>
              </div>
              <div class="flex gap-1.5">
                <UiButton
                  v-if="cliStatus && !cliStatus.installed"
                  variant="primary"
                  size="sm"
                  :disabled="cliBusy || !cliStatus.sourceFound"
                  @click="handleInstallCli"
                >
                  <Download class="h-3.5 w-3.5" /> 安装到 PATH
                </UiButton>
                <UiButton
                  v-else-if="cliStatus?.installed"
                  variant="secondary"
                  size="sm"
                  :disabled="cliBusy"
                  @click="handleUninstallCli"
                >
                  <Trash2 class="h-3.5 w-3.5" /> 卸载命令行
                </UiButton>
              </div>
            </div>
            <p class="text-[11px] text-[var(--muted-foreground)]">
              <template v-if="cliStatus">
                目标路径：<code class="font-mono text-[var(--foreground)]">{{
                  cliStatus.targetDir
                }}</code
                >（仅修改当前用户 PATH，Windows 优先 D 盘、无 D 盘自动选 C 盘，可随时一键卸载）
              </template>
              <template v-else>
                在桌面端运行可一键将 ottok 安装到用户 PATH，无需手动配置环境变量。
              </template>
            </p>
            <div
              v-if="cliFeedback"
              class="rounded-md px-2.5 py-1.5 text-[11px]"
              :class="
                cliFeedback.kind === 'error'
                  ? 'bg-[var(--destructive)]/12 text-[var(--destructive)]'
                  : 'bg-[var(--success)]/12 text-[var(--success)]'
              "
            >
              {{ cliFeedback.text }}
            </div>
          </div>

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
                  class="rounded border border-[var(--border)] bg-[var(--muted)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--muted-foreground)]"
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
                v-for="item in COPYABLE_COMMANDS"
                :key="item.id"
                class="ot-tile flex items-center justify-between gap-2 !py-2"
              >
                <div class="min-w-0">
                  <div class="text-[11px] text-[var(--muted-foreground)]">{{ item.title }}</div>
                  <code
                    class="mt-0.5 block truncate font-mono text-[11px] text-[var(--foreground)]"
                  >
                    {{ item.cmd }}
                  </code>
                </div>
                <button
                  type="button"
                  class="inline-flex h-7 shrink-0 cursor-pointer items-center gap-1 rounded-md border border-[var(--border)] bg-[var(--card)] px-2 text-[11px] text-[var(--foreground)] transition hover:bg-[var(--muted)]"
                  @click="copyCmd(item.id, item.cmd)"
                >
                  <Check v-if="copiedId === item.id" class="h-3 w-3 text-[var(--success)]" />
                  <Copy v-else class="h-3 w-3" />
                  <span>{{ copiedId === item.id ? '已复制' : '复制' }}</span>
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>
