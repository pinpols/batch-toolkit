<script setup lang="ts">
import { ref, watch } from 'vue'
import {
  Check,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  HelpCircle,
  RefreshCw,
  Terminal,
  Trash2,
  X,
} from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { getCliInstallStatus, installCli, revealInFolder, uninstallCli } from '@/lib/ipc'
import { checkAppUpdate, getDiagnosticSummary } from '@/lib/ipcOps'
import type { AppUpdateCheckResult, DiagnosticSummary } from '@/types/ops'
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
const updateBusy = ref(false)
const updateResult = ref<AppUpdateCheckResult | null>(null)
const updateError = ref<string | null>(null)
const diagSummary = ref<DiagnosticSummary | null>(null)
const diagCopied = ref(false)

async function handleCheckUpdate() {
  updateBusy.value = true
  updateError.value = null
  try {
    updateResult.value = await checkAppUpdate()
  } catch (e) {
    updateError.value = String(e)
  } finally {
    updateBusy.value = false
  }
}

async function handleCopyDiag() {
  try {
    const summary = diagSummary.value ?? (await getDiagnosticSummary())
    diagSummary.value = summary
    await navigator.clipboard.writeText(summary.summaryText)
    diagCopied.value = true
    window.setTimeout(() => {
      diagCopied.value = false
    }, 1800)
  } catch {
    // 剪贴板不可用时静默
  }
}

async function handleOpenLogDir() {
  try {
    const summary = diagSummary.value ?? (await getDiagnosticSummary())
    diagSummary.value = summary
    await revealInFolder(summary.logDir)
  } catch {
    // 非桌面端忽略
  }
}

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
  { key: '⌘1 ~ ⌘9', label: '切换 9 大功能模块' },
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

          <!-- 工具运行日志（5MB 滚动）与手动检查更新 -->
          <div class="ot-tile flex flex-col gap-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="text-xs font-medium text-[var(--foreground)]">
                版本更新与本地排障日志
              </span>
              <div class="flex flex-wrap items-center gap-1.5">
                <UiButton
                  variant="secondary"
                  size="sm"
                  :disabled="updateBusy"
                  @click="handleCheckUpdate"
                >
                  <RefreshCw class="h-3.5 w-3.5" :class="updateBusy ? 'animate-spin' : ''" />
                  检查更新
                </UiButton>
                <UiButton variant="secondary" size="sm" @click="handleOpenLogDir">
                  <FolderOpen class="h-3.5 w-3.5" /> 打开日志目录
                </UiButton>
                <UiButton variant="secondary" size="sm" @click="handleCopyDiag">
                  <Check v-if="diagCopied" class="h-3.5 w-3.5 text-[var(--success)]" />
                  <Copy v-else class="h-3.5 w-3.5" />
                  {{ diagCopied ? '已复制摘要' : '复制诊断摘要' }}
                </UiButton>
              </div>
            </div>
            <p class="text-[11px] text-[var(--muted-foreground)]">
              本地日志按 5 MiB 自动轮转（最多保留 3
              份，严禁记录业务数据与凭据）；检查更新仅在点击时单次请求，平时 0 网络请求。
            </p>
            <div
              v-if="updateResult"
              class="flex flex-wrap items-center justify-between gap-2 rounded-md bg-[var(--muted)]/70 px-2.5 py-1.5 text-[11px]"
            >
              <span>
                <template v-if="updateResult.hasUpdate">
                  发现新版本 <strong class="font-mono">v{{ updateResult.latestVersion }}</strong
                  >（当前 v{{ updateResult.currentVersion }}）
                </template>
                <template v-else>
                  当前已是最新版本（<span class="font-mono">v{{ updateResult.currentVersion }}</span
                  >）
                </template>
              </span>
              <a
                v-if="updateResult.hasUpdate"
                :href="updateResult.releaseUrl"
                target="_blank"
                rel="noopener noreferrer"
                class="inline-flex items-center gap-1 font-medium text-[var(--primary)] hover:underline"
              >
                前往下载 <ExternalLink class="h-3 w-3" />
              </a>
            </div>
            <div
              v-if="updateError"
              class="rounded-md bg-[var(--destructive)]/10 px-2.5 py-1.5 text-[11px] text-[var(--destructive)]"
            >
              {{ updateError }}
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
