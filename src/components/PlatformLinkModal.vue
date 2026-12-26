<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Cloud, Download, FileCode2, LogOut, RefreshCw, UploadCloud, X } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import UiTabs from '@/components/ui/UiTabs.vue'
import { formatBytes } from '@/lib/format'
import {
  createTaskId,
  pickSavePath,
  platformDownloadErrors,
  platformListTemplates,
  platformListUploadTargets,
  platformLogin,
  platformLogout,
  platformTemplateToSchema,
  platformUploadChunked,
  writeTextFile,
} from '@/lib/ipc'
import type {
  DeepLinkPayload,
  PlatformChannelSummary,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
  PlatformUploadTarget,
  TaskProgress,
} from '@/types/toolkit'

const URL_STORAGE_KEY = 'ottok.platformBaseUrl'

const props = defineProps<{
  open: boolean
  status: PlatformSessionStatus
  currentFilePath: string
  deepLink?: DeepLinkPayload | null
}>()

const emit = defineEmits<{
  close: []
  statusChange: [status: PlatformSessionStatus]
  openLocalFile: [path: string]
  taskStart: [taskId: string, label: string]
  taskProgress: [progress: TaskProgress]
  taskEnd: []
  notify: [kind: 'info' | 'error', message: string]
}>()

const activeTab = ref<'templates' | 'upload' | 'errors'>('templates')
const baseUrl = ref(loadSavedUrl())
const username = ref('')
const password = ref('')
const submitting = ref(false)
const inlineFeedback = ref<{ kind: 'info' | 'error'; text: string } | null>(null)

const authorities = computed(() => new Set(props.status.authorities ?? []))
const isSystemTenant = computed(() => !props.status.tenantId || props.status.tenantId === 'system')
const isAdmin = computed(() => authorities.value.has('ROLE_ADMIN'))
const isAuditor = computed(() => authorities.value.has('ROLE_AUDITOR'))
const isTenantAdmin = computed(() => authorities.value.has('ROLE_TENANT_ADMIN'))
const isTenantUser = computed(() => authorities.value.has('ROLE_TENANT_USER'))

const canViewTemplates = computed(() => isAdmin.value || isTenantAdmin.value || isAuditor.value)
const canUpload = computed(() => isTenantAdmin.value && !isSystemTenant.value)

const visibleTabs = computed(() => {
  const list: Array<{ id: 'templates' | 'upload' | 'errors'; label: string }> = []
  if (canViewTemplates.value) list.push({ id: 'templates', label: '模板契约' })
  if (canUpload.value) list.push({ id: 'upload', label: '分片直投' })
  list.push({ id: 'errors', label: '错误排障' })
  return list
})

const roleHint = computed(() => {
  if (!props.status.connected) return ''
  if (isAdmin.value && isSystemTenant.value) {
    return '当前为平台超管（system），不含业务租户上传通道；如需分片直投，请使用「租户管理员」账号登录。'
  }
  if (isAuditor.value) {
    return '当前为平台只读审计账号，仅支持查看模板契约与错误排障，不支持分片上传。'
  }
  if (isTenantUser.value && !isTenantAdmin.value) {
    return '当前为租户只读账号，仅支持按 fileId 拉取错误行排障；如需直投上传或导出模板，请使用租户管理员账号。'
  }
  return ''
})

watch(
  visibleTabs,
  (tabs) => {
    if (tabs.length > 0 && !tabs.some((t) => t.id === activeTab.value)) {
      activeTab.value = tabs[0].id
    }
  },
  { immediate: true },
)

const templates = ref<PlatformFileTemplateSummary[]>([])
const targets = ref<PlatformUploadTarget[]>([])
const channels = ref<PlatformChannelSummary[]>([])
const loadingRemote = ref(false)

const channelCode = ref('')
const resumeFileId = ref('')
const confirmArrival = ref(true)
const errorFileId = ref('')

function loadSavedUrl(): string {
  try {
    return window.localStorage.getItem(URL_STORAGE_KEY) || 'http://localhost:18080'
  } catch {
    return 'http://localhost:18080'
  }
}

function saveUrl(url: string) {
  try {
    window.localStorage.setItem(URL_STORAGE_KEY, url)
  } catch {
    // 忽略受限环境存储异常
  }
}

async function handleLogin() {
  inlineFeedback.value = null
  if (!baseUrl.value.trim() || !username.value.trim() || !password.value) {
    inlineFeedback.value = { kind: 'error', text: '请完整填写平台地址、账号与密码' }
    return
  }
  submitting.value = true
  try {
    const next = await platformLogin(baseUrl.value.trim(), username.value.trim(), password.value)
    saveUrl(baseUrl.value.trim())
    password.value = ''
    inlineFeedback.value = null
    emit('statusChange', next)
    emit('notify', 'info', `已连接 OtterFlow 平台：${next.username} @ ${next.tenantId}`)
    void refreshRemoteData()
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: String(e) }
  } finally {
    submitting.value = false
  }
}

async function handleLogout() {
  inlineFeedback.value = null
  submitting.value = true
  try {
    const next = await platformLogout()
    templates.value = []
    targets.value = []
    channels.value = []
    emit('statusChange', next)
    emit('notify', 'info', '已断开平台连接，恢复纯离线模式')
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: String(e) }
  } finally {
    submitting.value = false
  }
}

async function refreshRemoteData() {
  if (!props.status.connected) return
  loadingRemote.value = true
  try {
    const [tplList, uploadMeta] = await Promise.all([
      canViewTemplates.value ? platformListTemplates() : Promise.resolve([]),
      canUpload.value
        ? platformListUploadTargets()
        : Promise.resolve([[], []] as [PlatformUploadTarget[], PlatformChannelSummary[]]),
    ])
    templates.value = tplList
    targets.value = uploadMeta[0]
    channels.value = uploadMeta[1]
    if (!channelCode.value && uploadMeta[1][0]) {
      channelCode.value = uploadMeta[1][0].channelCode
    }
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    loadingRemote.value = false
  }
}

async function handleExportTemplateSchema(tpl: PlatformFileTemplateSummary) {
  try {
    const schema = await platformTemplateToSchema(tpl)
    const savePath = await pickSavePath(`${tpl.templateCode.toLowerCase()}.ottok-schema.json`)
    if (!savePath) return
    await writeTextFile(savePath, JSON.stringify(schema, null, 2))
    emit('notify', 'info', `已保存平台契约模板：${savePath}`)
  } catch (e) {
    emit('notify', 'error', String(e))
  }
}

async function handleStartChunkUpload() {
  if (!props.currentFilePath) {
    emit('notify', 'error', '请先在工作台打开要上传的本地文件')
    return
  }
  if (!channelCode.value.trim()) {
    emit('notify', 'error', '请选择或填写平台通道编码（channelCode）')
    return
  }
  const resumeId = resumeFileId.value.trim() ? Number(resumeFileId.value.trim()) : null
  if (resumeId !== null && (!Number.isInteger(resumeId) || resumeId <= 0)) {
    emit('notify', 'error', '续传 fileId 必须为正整数')
    return
  }
  const taskId = createTaskId('platform-upload')
  emit('taskStart', taskId, `平台分片直投（${channelCode.value.trim()}）`)
  emit('close')
  try {
    const report = await platformUploadChunked(
      taskId,
      {
        filePath: props.currentFilePath,
        channelCode: channelCode.value.trim(),
        confirmArrival: confirmArrival.value,
        resumeFileId: resumeId,
      },
      (p) => emit('taskProgress', p),
    )
    emit(
      'notify',
      'info',
      `直投完成（fileId=${report.fileId}，共 ${report.totalChunks} 片，续传跳过 ${report.skippedChunks} 片，${formatBytes(report.totalBytes)}）`,
    )
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    emit('taskEnd')
  }
}

async function handleDownloadErrors() {
  const id = Number(errorFileId.value.trim())
  if (!Number.isInteger(id) || id <= 0) {
    emit('notify', 'error', '请输入有效的平台文件 ID（正整数）')
    return
  }
  const savePath = await pickSavePath(`file-${id}-errors.csv`)
  if (!savePath) return
  submitting.value = true
  try {
    const res = await platformDownloadErrors(id, savePath)
    emit('notify', 'info', `已拉取错误行（${formatBytes(res.bytesWritten)}）：${res.savedPath}`)
    emit('openLocalFile', res.savedPath)
    emit('close')
  } catch (e) {
    emit('notify', 'error', String(e))
  } finally {
    submitting.value = false
  }
}

watch(
  () => props.deepLink,
  (link) => {
    if (!link) return
    if (link.server) baseUrl.value = link.server
    if (link.channelCode) channelCode.value = link.channelCode
    if (link.fileId) errorFileId.value = String(link.fileId)
    if (link.action === 'upload') activeTab.value = 'upload'
    else if (link.action === 'errors') activeTab.value = 'errors'
    else if (link.action === 'template') activeTab.value = 'templates'
  },
  { immediate: true },
)

watch(
  () => props.open,
  (val) => {
    if (val) {
      inlineFeedback.value = null
      if (props.status.connected && templates.value.length === 0) {
        void refreshRemoteData()
      }
    }
  },
)
</script>

<template>
  <Transition name="overlay-fade">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/35 px-4 backdrop-blur-xs"
      @mousedown.self="emit('close')"
    >
      <div
        class="flex max-h-[85vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl"
      >
        <div
          class="flex items-center justify-between border-b border-[var(--border)] px-4 py-3 text-xs"
        >
          <div class="flex items-center gap-2 font-semibold text-[var(--foreground)]">
            <Cloud
              class="h-4 w-4"
              :class="status.connected ? 'text-[var(--success)]' : 'text-[var(--muted-foreground)]'"
            />
            <span>OtterFlow 平台</span>
            <UiBadge :tone="status.connected ? 'success' : 'neutral'">
              {{ status.connected ? `${status.username} @ ${status.tenantId}` : '未连接' }}
            </UiBadge>
          </div>
          <div class="flex items-center gap-1.5">
            <UiButton
              v-if="status.connected"
              size="sm"
              variant="ghost"
              :disabled="submitting"
              @click="handleLogout"
            >
              <LogOut class="h-3.5 w-3.5" /> 断开
            </UiButton>
            <button
              type="button"
              class="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
              aria-label="关闭平台联动窗口"
              @click="emit('close')"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div
          v-if="inlineFeedback"
          class="mx-4 mt-3 rounded-lg border px-3 py-2 text-xs"
          :class="
            inlineFeedback.kind === 'error'
              ? 'border-[var(--destructive)]/30 bg-[var(--destructive)]/10 text-[var(--destructive)]'
              : 'border-[var(--primary)]/25 bg-[var(--primary)]/10 text-[var(--primary)]'
          "
        >
          {{ inlineFeedback.text }}
        </div>

        <!-- 未连接：可选登录表单 -->
        <div v-if="!status.connected" class="flex flex-col gap-3.5 p-4 text-xs">
          <p class="text-[11px] text-[var(--muted-foreground)]">
            连接后可同步平台模板、直传文件与拉取错误行；断开后恢复纯离线。
          </p>
          <div class="grid gap-3">
            <label class="flex flex-col gap-1">
              <span class="text-[11px] font-medium text-[var(--muted-foreground)]">平台地址</span>
              <input
                v-model="baseUrl"
                type="text"
                placeholder="http://localhost:18080"
                class="ot-input font-mono"
              />
            </label>
            <div class="grid grid-cols-2 gap-3">
              <label class="flex flex-col gap-1">
                <span class="text-[11px] font-medium text-[var(--muted-foreground)]">账号</span>
                <input v-model="username" type="text" placeholder="admin" class="ot-input" />
              </label>
              <label class="flex flex-col gap-1">
                <span class="text-[11px] font-medium text-[var(--muted-foreground)]">密码</span>
                <input
                  v-model="password"
                  type="password"
                  placeholder="••••••••"
                  class="ot-input"
                  @keydown.enter="handleLogin"
                />
              </label>
            </div>
          </div>
          <div class="flex justify-end pt-1">
            <UiButton variant="primary" :disabled="submitting" @click="handleLogin">
              <Cloud class="h-3.5 w-3.5" /> {{ submitting ? '连接中…' : '登录连接' }}
            </UiButton>
          </div>
        </div>

        <!-- 已连接：按角色权限展示联动能力面板 -->
        <div v-else class="flex min-h-0 flex-1 flex-col">
          <div
            v-if="roleHint"
            class="border-b border-[var(--warning)]/25 bg-[var(--warning)]/8 px-4 py-2 text-[11px] leading-relaxed text-[var(--warning)]"
          >
            {{ roleHint }}
          </div>
          <div
            class="flex items-center justify-between border-b border-[var(--border)]/60 px-4 py-2.5"
          >
            <UiTabs v-model="activeTab" :items="visibleTabs" />
            <UiButton
              v-if="canViewTemplates || canUpload"
              size="sm"
              variant="secondary"
              :disabled="loadingRemote"
              @click="refreshRemoteData"
            >
              <RefreshCw class="h-3.5 w-3.5" :class="loadingRemote ? 'animate-spin' : ''" /> 刷新
            </UiButton>
          </div>

          <div class="flex-1 overflow-y-auto p-4 text-xs">
            <!-- 1. 模板契约 -->
            <div v-if="activeTab === 'templates'" class="flex flex-col gap-2.5">
              <div
                v-if="templates.length === 0"
                class="py-8 text-center text-[var(--muted-foreground)]"
              >
                {{ loadingRemote ? '正在拉取平台文件模板…' : '当前租户暂无可用文件模板' }}
              </div>
              <div
                v-for="tpl in templates"
                :key="tpl.id"
                class="flex items-center justify-between gap-3 rounded-xl border border-[var(--border)]/80 bg-[var(--canvas)]/60 px-3.5 py-2.5"
              >
                <div class="min-w-0">
                  <div class="flex items-center gap-2 font-medium text-[var(--foreground)]">
                    <span class="truncate">{{ tpl.templateName || tpl.templateCode }}</span>
                    <UiBadge tone="neutral">{{ tpl.templateCode }}</UiBadge>
                    <UiBadge tone="primary">{{ tpl.charset }} · "{{ tpl.delimiter }}"</UiBadge>
                  </div>
                  <div
                    v-if="tpl.description"
                    class="mt-0.5 truncate text-[11px] text-[var(--muted-foreground)]"
                  >
                    {{ tpl.description }}
                  </div>
                </div>
                <UiButton size="sm" variant="secondary" @click="handleExportTemplateSchema(tpl)">
                  <FileCode2 class="h-3.5 w-3.5" /> 导出本地契约
                </UiButton>
              </div>
            </div>

            <!-- 2. 流式分片直投 -->
            <div v-else-if="activeTab === 'upload'" class="flex flex-col gap-3.5">
              <div class="rounded-xl border border-[var(--border)]/80 bg-[var(--canvas)]/60 p-3">
                <div class="text-[11px] text-[var(--muted-foreground)]">当前待投递文件</div>
                <div class="mt-1 truncate font-mono text-[var(--foreground)]">
                  {{ currentFilePath || '尚未打开文件（请先拖入或 ⌘O 选择本地文件）' }}
                </div>
              </div>

              <div class="grid grid-cols-2 gap-3">
                <label class="flex flex-col gap-1">
                  <span class="text-[11px] font-medium text-[var(--muted-foreground)]">
                    接收通道（channelCode）
                  </span>
                  <select v-if="channels.length > 0" v-model="channelCode" class="ot-select">
                    <option v-for="c in channels" :key="c.id" :value="c.channelCode">
                      {{ c.channelName }} ({{ c.channelCode }})
                    </option>
                  </select>
                  <input
                    v-else
                    v-model="channelCode"
                    type="text"
                    placeholder="如 SFTP_INBOUND_01"
                    class="ot-input font-mono"
                  />
                </label>
                <label class="flex flex-col gap-1">
                  <span class="text-[11px] font-medium text-[var(--muted-foreground)]">
                    断点续传 fileId（可选）
                  </span>
                  <input
                    v-model="resumeFileId"
                    type="text"
                    placeholder="首次上传留空"
                    class="ot-input font-mono"
                  />
                </label>
              </div>

              <label class="inline-flex items-center gap-2 text-[var(--foreground)]">
                <input v-model="confirmArrival" type="checkbox" class="rounded" />
                <span>全部分片合并完成后自动调用「确认文件到达」触发跑批</span>
              </label>

              <div v-if="targets.length > 0" class="text-[11px] text-[var(--muted-foreground)]">
                已配置到达组目标：{{ targets.map((t) => t.fileGroupCode).join('、') }}
              </div>

              <div class="flex justify-end">
                <UiButton
                  variant="primary"
                  :disabled="!currentFilePath"
                  @click="handleStartChunkUpload"
                >
                  <UploadCloud class="h-3.5 w-3.5" /> 开始 4 MiB 流式分片直投
                </UiButton>
              </div>
            </div>

            <!-- 3. 平台失败错误行拉取 -->
            <div v-else class="flex flex-col gap-3.5">
              <div class="text-[var(--muted-foreground)]">
                输入平台批处理中报错的 <code class="font-mono">fileId</code>，一键流式下载错误记录
                CSV 到本地，并自动在 OttoK 中打开用于检索与坏行修复。
              </div>
              <div class="flex items-end gap-3">
                <label class="flex flex-1 flex-col gap-1">
                  <span class="text-[11px] font-medium text-[var(--muted-foreground)]">
                    平台文件 ID（fileId）
                  </span>
                  <input
                    v-model="errorFileId"
                    type="text"
                    placeholder="例如 1024"
                    class="ot-input font-mono"
                    @keydown.enter="handleDownloadErrors"
                  />
                </label>
                <UiButton variant="primary" :disabled="submitting" @click="handleDownloadErrors">
                  <Download class="h-3.5 w-3.5" /> 拉取并打开排障
                </UiButton>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>
