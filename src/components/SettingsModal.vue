<script setup lang="ts">
import { ref, watch } from 'vue'
import {
  Check,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  Monitor,
  Moon,
  RefreshCw,
  Settings,
  Sun,
  Terminal,
  Trash2,
  X,
} from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import { useTheme } from '@/composables/useTheme'
import { getCliInstallStatus, installCli, revealInFolder, uninstallCli } from '@/lib/ipc'
import { checkAppUpdate, cleanupLocalData, getDiagnosticSummary } from '@/lib/ipcOps'
import type { AppUpdateCheckResult, DiagnosticSummary, LocalDataCleanupReport } from '@/types/ops'
import type { CliInstallStatus } from '@/types/toolkit'

const props = defineProps<{
  open: boolean
}>()

const emit = defineEmits<{
  close: []
}>()

const { mode: themeMode, setThemeMode } = useTheme()

const cliStatus = ref<CliInstallStatus | null>(null)
const cliBusy = ref(false)
const cliFeedback = ref<{ kind: 'info' | 'error'; text: string } | null>(null)
const updateBusy = ref(false)
const updateResult = ref<AppUpdateCheckResult | null>(null)
const updateError = ref<string | null>(null)
const diagSummary = ref<DiagnosticSummary | null>(null)
const diagCopied = ref(false)
const cleanupConfirmOpen = ref(false)
const cleanupAlsoCli = ref(true)
const cleanupBusy = ref(false)
const cleanupResult = ref<LocalDataCleanupReport | null>(null)
const cleanupError = ref<string | null>(null)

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

async function handleConfirmCleanup() {
  if (cleanupBusy.value) return
  cleanupBusy.value = true
  cleanupError.value = null
  cleanupResult.value = null
  try {
    const report = await cleanupLocalData(cleanupAlsoCli.value)
    // 同步清理前端本地偏好（主题、最近文件、快捷键提示等），不触碰任何业务数据文件
    try {
      window.localStorage.clear()
    } catch {
      // 忽略受限存储环境
    }
    cleanupResult.value = report
    cleanupConfirmOpen.value = false
    diagSummary.value = null
    await refreshCliStatus()
  } catch (e) {
    cleanupError.value = String(e)
  } finally {
    cleanupBusy.value = false
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      cliFeedback.value = null
      cleanupConfirmOpen.value = false
      cleanupError.value = null
      void refreshCliStatus()
    }
  },
)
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
            <Settings class="h-4 w-4 text-[var(--primary)]" />
            <span>偏好设置与系统维护</span>
          </div>
          <button
            type="button"
            class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            aria-label="关闭设置"
            @click="emit('close')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <div class="flex flex-col gap-3.5 overflow-y-auto p-4">
          <!-- 1. 外观主题 -->
          <div class="ot-tile flex items-center justify-between gap-3">
            <div>
              <div class="text-xs font-medium text-[var(--foreground)]">外观主题</div>
              <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
                支持明亮、暗黑与跟随系统三态无缝切换
              </p>
            </div>
            <div class="inline-flex items-center gap-1 rounded-lg bg-[var(--muted)] p-0.5 text-xs">
              <button
                v-for="opt in [
                  { id: 'light', label: '明亮', icon: Sun },
                  { id: 'dark', label: '暗黑', icon: Moon },
                  { id: 'system', label: '跟随系统', icon: Monitor },
                ] as const"
                :key="opt.id"
                type="button"
                class="inline-flex min-h-7 cursor-pointer items-center gap-1 rounded-md px-2.5 py-1 transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                :class="
                  themeMode === opt.id
                    ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-xs'
                    : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
                "
                @click="setThemeMode(opt.id)"
              >
                <component :is="opt.icon" class="h-3.5 w-3.5" />
                {{ opt.label }}
              </button>
            </div>
          </div>

          <!-- 2. 命令行工具 ottok 可选安装 -->
          <div class="ot-tile flex flex-col gap-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-medium text-[var(--foreground)]">
                <Terminal class="h-3.5 w-3.5 text-[var(--primary)]" />
                <span>命令行工具 ottok（可选安装）</span>
                <UiBadge v-if="cliStatus?.installed" tone="success">已安装</UiBadge>
                <UiBadge v-else-if="cliStatus" tone="neutral">未安装</UiBadge>
              </div>
              <div v-if="cliStatus" class="flex items-center gap-1.5">
                <UiButton
                  v-if="!cliStatus.installed"
                  variant="primary"
                  size="sm"
                  :disabled="cliBusy || !cliStatus.sourceFound"
                  @click="handleInstallCli"
                >
                  <Download class="h-3.5 w-3.5" /> 安装命令行
                </UiButton>
                <UiButton
                  v-else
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
                >（仅修改当前用户 PATH，Windows 优先 D 盘、无 D 盘自动选 C 盘）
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

          <!-- 3. 版本检查更新与本地排障日志 -->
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

          <!-- 4. 卸载前本地数据清理 -->
          <div class="ot-tile flex flex-col gap-2 border-[var(--destructive)]/25">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="text-xs font-medium text-[var(--foreground)]"> 卸载前清理本地数据 </span>
              <UiButton
                v-if="!cleanupConfirmOpen"
                variant="secondary"
                size="sm"
                :disabled="cleanupBusy"
                @click="cleanupConfirmOpen = true"
              >
                <Trash2 class="h-3.5 w-3.5 text-[var(--destructive)]" /> 清理全部本地数据
              </UiButton>
            </div>
            <p class="text-[11px] text-[var(--muted-foreground)]">
              一键清空 OttoK
              自有的滚动日志、任务历史、崩溃恢复点、重命名撤销日志与界面偏好（绝不触碰任何业务数据文件），便于干净卸载。
            </p>
            <label
              class="inline-flex h-7 cursor-pointer items-center gap-1.5 text-[11px] text-[var(--muted-foreground)]"
            >
              <input v-model="cleanupAlsoCli" type="checkbox" class="accent-[var(--primary)]" />
              <span>同时卸载 ottok 命令行并清理用户 Shell / PATH 配置</span>
            </label>

            <div
              v-if="cleanupConfirmOpen"
              class="flex flex-wrap items-center justify-between gap-2 rounded-md border border-[var(--destructive)]/35 bg-[var(--destructive)]/8 px-2.5 py-2 text-[11px]"
            >
              <span class="text-[var(--foreground)]">
                确认清空本机 OttoK 配置与日志？此操作不可撤销。
              </span>
              <div class="flex items-center gap-1.5">
                <UiButton
                  variant="ghost"
                  size="sm"
                  :disabled="cleanupBusy"
                  @click="cleanupConfirmOpen = false"
                >
                  取消
                </UiButton>
                <UiButton
                  variant="destructive"
                  size="sm"
                  :disabled="cleanupBusy"
                  @click="handleConfirmCleanup"
                >
                  <Trash2 class="h-3.5 w-3.5" /> {{ cleanupBusy ? '清理中…' : '确认清理' }}
                </UiButton>
              </div>
            </div>

            <div
              v-if="cleanupResult"
              class="rounded-md bg-[var(--success)]/12 px-2.5 py-1.5 text-[11px] text-[var(--success)]"
            >
              {{ cleanupResult.message }}
            </div>
            <div
              v-if="cleanupError"
              class="rounded-md bg-[var(--destructive)]/10 px-2.5 py-1.5 text-[11px] text-[var(--destructive)]"
            >
              {{ cleanupError }}
            </div>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>
