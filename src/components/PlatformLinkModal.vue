<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { Cloud, LogOut, RefreshCw, Search, X } from 'lucide-vue-next'

import PlatformLoginForm from '@/components/PlatformLoginForm.vue'
import PlatformTemplatesTab from '@/components/PlatformTemplatesTab.vue'
import PlatformTransferTabs from '@/components/PlatformTransferTabs.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import UiTabs from '@/components/ui/UiTabs.vue'
import { usePlatformCredentials } from '@/composables/usePlatformCredentials'
import { formatBytes } from '@/lib/format'
import {
  createTaskId,
  pickSavePath,
  platformDownloadErrors,
  platformListUploadTargets,
  platformLogin,
  platformLogout,
  platformTemplateToSchema,
  platformUploadChunked,
  writeTextFile,
} from '@/lib/ipc'
import { platformListTemplates, platformListTenants, platformSwitchTenant } from '@/lib/ipcOps'
import type {
  DeepLinkPayload,
  PlatformChannelSummary,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
  PlatformTenantSummary,
  PlatformUploadTarget,
  TaskProgress,
} from '@/types/toolkit'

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
const {
  baseUrl,
  username,
  password,
  rememberPassword,
  hasSavedPassword,
  persistRememberChoice,
  hydrateSavedPassword,
  persistAfterLogin,
  clearSavedPassword,
} = usePlatformCredentials()
const submitting = ref(false)
const inlineFeedback = ref<{ kind: 'info' | 'error'; text: string } | null>(null)

const authorities = computed(() => new Set(props.status.authorities ?? []))
const isSystemTenant = computed(() => !props.status.tenantId || props.status.tenantId === 'system')
const isAdmin = computed(() => authorities.value.has('ROLE_ADMIN'))
const isAuditor = computed(() => authorities.value.has('ROLE_AUDITOR'))
const isTenantAdmin = computed(() => authorities.value.has('ROLE_TENANT_ADMIN'))
const isTenantUser = computed(() => authorities.value.has('ROLE_TENANT_USER'))

const canSwitchTenant = computed(() => isAdmin.value || isAuditor.value)
const canViewTemplates = computed(() => isAdmin.value || isTenantAdmin.value || isAuditor.value)
const canUpload = computed(() => (isTenantAdmin.value || isAdmin.value) && !isSystemTenant.value)

const tenants = ref<PlatformTenantSummary[]>([])
const switchingTenant = ref(false)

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
    return tenants.value.length > 0
      ? '当前位于 system 作用域，请从上方切换目标业务租户以查看模板或执行分片直投。'
      : '当前为平台超管（system）且尚未检测到可用业务租户，请先在 OtterFlow 控制台创建租户。'
  }
  if (isAuditor.value) {
    return '当前为平台只读审计账号，可切换租户查看模板契约与拉取错误行，不支持分片上传。'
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

const TEMPLATE_PAGE_SIZE = 15

const templates = ref<PlatformFileTemplateSummary[]>([])
const templateTotal = ref(0)
const templatePageNo = ref(1)
const templateHasMore = ref(false)
const templateKeyword = ref('')
let searchTimer: ReturnType<typeof setTimeout> | null = null

const targets = ref<PlatformUploadTarget[]>([])
const channels = ref<PlatformChannelSummary[]>([])
const loadingRemote = ref(false)

const channelCode = ref('')
const resumeFileId = ref('')
const confirmArrival = ref(true)
const errorFileId = ref('')

async function handleClearSavedPassword() {
  await clearSavedPassword()
  inlineFeedback.value = { kind: 'info', text: '已从系统钥匙串清除该账号的保存密码' }
}

async function handleLogin() {
  inlineFeedback.value = null
  const url = baseUrl.value.trim()
  const user = username.value.trim()
  const pwd = password.value
  if (!url || !user || !pwd) {
    inlineFeedback.value = { kind: 'error', text: '请完整填写平台地址、账号与密码' }
    return
  }
  submitting.value = true
  try {
    const next = await platformLogin(url, user, pwd)
    await persistAfterLogin(url, user, pwd)
    password.value = ''
    inlineFeedback.value = null
    emit('statusChange', next)
    void refreshRemoteData(next)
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
    tenants.value = []
    templates.value = []
    templateTotal.value = 0
    templatePageNo.value = 1
    templateHasMore.value = false
    templateKeyword.value = ''
    targets.value = []
    channels.value = []
    emit('statusChange', next)
    emit('notify', 'info', '已断开平台连接，恢复纯离线模式')
    void hydrateSavedPassword()
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: String(e) }
  } finally {
    submitting.value = false
  }
}

async function handleSwitchTenant(targetTenantId: string) {
  if (!targetTenantId || targetTenantId === props.status.tenantId) return
  switchingTenant.value = true
  inlineFeedback.value = null
  try {
    const next = await platformSwitchTenant(targetTenantId)
    channelCode.value = ''
    templatePageNo.value = 1
    templateKeyword.value = ''
    emit('statusChange', next)
    await refreshRemoteData(next, false)
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: String(e) }
  } finally {
    switchingTenant.value = false
  }
}

async function fetchTemplatePage(pageNo = 1) {
  if (!props.status.connected || !canViewTemplates.value) return
  loadingRemote.value = true
  inlineFeedback.value = null
  try {
    const page = await platformListTemplates(templateKeyword.value, pageNo, TEMPLATE_PAGE_SIZE)
    templates.value = page.items
    templateTotal.value = page.total
    templatePageNo.value = page.pageNo
    templateHasMore.value = page.hasMore
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: String(e) }
  } finally {
    loadingRemote.value = false
  }
}

function scheduleTemplateSearch() {
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => {
    void fetchTemplatePage(1)
  }, 260)
}

function clearTemplateSearch() {
  if (searchTimer) clearTimeout(searchTimer)
  templateKeyword.value = ''
  void fetchTemplatePage(1)
}

onBeforeUnmount(() => {
  if (searchTimer) clearTimeout(searchTimer)
})

async function refreshRemoteData(overrideStatus?: PlatformSessionStatus, loadTenants = true) {
  let current = overrideStatus ?? props.status
  if (!current.connected) return
  const auths = new Set(current.authorities ?? [])
  const allowSwitch = auths.has('ROLE_ADMIN') || auths.has('ROLE_AUDITOR')
  loadingRemote.value = true
  inlineFeedback.value = null
  try {
    if (allowSwitch && loadTenants) {
      const tenantList = await platformListTenants()
      tenants.value = tenantList
      // 平台超管/审计首次登录后自动切到第一个启用中的业务租户，避免停留在空 system 作用域
      if (!current.tenantId || current.tenantId === 'system') {
        const firstBiz =
          tenantList.find((t) => t.tenantId !== 'system' && t.status === 'ACTIVE') ??
          tenantList.find((t) => t.tenantId !== 'system')
        if (firstBiz) {
          current = await platformSwitchTenant(firstBiz.tenantId)
          emit('statusChange', current)
        }
      }
    }
    const sysTenant = !current.tenantId || current.tenantId === 'system'
    const allowTemplates =
      auths.has('ROLE_ADMIN') || auths.has('ROLE_TENANT_ADMIN') || auths.has('ROLE_AUDITOR')
    const allowUpload = (auths.has('ROLE_TENANT_ADMIN') || auths.has('ROLE_ADMIN')) && !sysTenant
    const [tplPage, uploadMeta] = await Promise.all([
      allowTemplates
        ? platformListTemplates(templateKeyword.value, templatePageNo.value, TEMPLATE_PAGE_SIZE)
        : Promise.resolve({
            items: [] as PlatformFileTemplateSummary[],
            total: 0,
            pageNo: 1,
            pageSize: TEMPLATE_PAGE_SIZE,
            hasMore: false,
          }),
      allowUpload
        ? platformListUploadTargets()
        : Promise.resolve([[], []] as [PlatformUploadTarget[], PlatformChannelSummary[]]),
    ])
    templates.value = tplPage.items
    templateTotal.value = tplPage.total
    templatePageNo.value = tplPage.pageNo
    templateHasMore.value = tplPage.hasMore
    targets.value = uploadMeta[0]
    channels.value = uploadMeta[1]
    if (!channelCode.value && uploadMeta[1][0]) {
      channelCode.value = uploadMeta[1][0].channelCode
    }
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: String(e) }
  } finally {
    loadingRemote.value = false
  }
}

async function handleExportTemplateSchema(tpl: PlatformFileTemplateSummary) {
  inlineFeedback.value = null
  try {
    const schema = await platformTemplateToSchema(tpl)
    const savePath = await pickSavePath(`${tpl.templateCode.toLowerCase()}.ottok-schema.json`)
    if (!savePath) return
    await writeTextFile(savePath, JSON.stringify(schema, null, 2))
    inlineFeedback.value = { kind: 'info', text: `已保存平台契约模板：${savePath}` }
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: String(e) }
  }
}

async function handleStartChunkUpload() {
  inlineFeedback.value = null
  if (!props.currentFilePath) {
    inlineFeedback.value = { kind: 'error', text: '请先在工作台打开要上传的本地文件' }
    return
  }
  if (!channelCode.value.trim()) {
    inlineFeedback.value = { kind: 'error', text: '请选择或填写平台通道编码（channelCode）' }
    return
  }
  const resumeId = resumeFileId.value.trim() ? Number(resumeFileId.value.trim()) : null
  if (resumeId !== null && (!Number.isInteger(resumeId) || resumeId <= 0)) {
    inlineFeedback.value = { kind: 'error', text: '续传 fileId 必须为正整数' }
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
  inlineFeedback.value = null
  const id = Number(errorFileId.value.trim())
  if (!Number.isInteger(id) || id <= 0) {
    inlineFeedback.value = { kind: 'error', text: '请输入有效的平台文件 ID（正整数）' }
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
    inlineFeedback.value = { kind: 'error', text: String(e) }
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
      } else if (!props.status.connected) {
        void hydrateSavedPassword()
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
        class="flex max-h-[82vh] w-full flex-col overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl transition-[max-width,height] duration-200"
        :class="status.connected ? 'h-[560px] max-w-2xl' : 'max-w-lg'"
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
            <UiBadge
              v-if="!status.connected || !canSwitchTenant"
              :tone="status.connected ? 'success' : 'neutral'"
            >
              {{ status.connected ? `${status.username} @ ${status.tenantId}` : '未连接' }}
            </UiBadge>
            <div v-else class="flex items-center gap-1.5">
              <UiBadge tone="success">{{ status.username }}</UiBadge>
              <select
                :value="status.tenantId ?? 'system'"
                :disabled="switchingTenant || loadingRemote"
                :title="
                  tenants.find((t) => t.tenantId === status.tenantId)?.tenantName ||
                  status.tenantId ||
                  'system'
                "
                aria-label="切换目标租户"
                class="ot-select !h-6 !w-auto max-w-[140px] !py-0 pl-2 pr-7 font-mono text-[11px] font-normal"
                @change="handleSwitchTenant(($event.target as HTMLSelectElement).value)"
              >
                <option v-if="isSystemTenant" value="system">system</option>
                <option v-for="t in tenants" :key="t.tenantId" :value="t.tenantId">
                  {{ t.tenantId }}
                </option>
              </select>
            </div>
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
        <PlatformLoginForm
          v-if="!status.connected"
          v-model:base-url="baseUrl"
          v-model:username="username"
          v-model:password="password"
          v-model:remember-password="rememberPassword"
          :submitting="submitting"
          :has-saved-password="hasSavedPassword"
          @submit="handleLogin"
          @clear-saved="handleClearSavedPassword"
          @remember-change="persistRememberChoice"
        />

        <!-- 已连接：按角色权限展示联动能力面板 -->
        <div v-else class="flex min-h-0 flex-1 flex-col">
          <div
            v-if="roleHint"
            class="border-b border-[var(--warning)]/25 bg-[var(--warning)]/8 px-4 py-2 text-[11px] leading-relaxed text-[var(--warning)]"
          >
            {{ roleHint }}
          </div>
          <div
            class="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)]/60 px-4 py-2.5"
          >
            <UiTabs v-model="activeTab" :items="visibleTabs" />
            <div class="flex items-center gap-2">
              <div v-if="activeTab === 'templates'" class="relative w-48">
                <Search
                  class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[var(--muted-foreground)]"
                />
                <input
                  v-model="templateKeyword"
                  type="text"
                  placeholder="搜索模板名称或编码…"
                  class="ot-input !h-7 w-full pr-7 pl-7 text-xs"
                  @input="scheduleTemplateSearch"
                  @keydown.enter="fetchTemplatePage(1)"
                />
                <button
                  v-if="templateKeyword"
                  type="button"
                  aria-label="清空搜索"
                  class="absolute top-1/2 right-1.5 inline-flex h-5 w-5 -translate-y-1/2 cursor-pointer items-center justify-center rounded text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)]"
                  @click="clearTemplateSearch"
                >
                  <X class="h-3 w-3" />
                </button>
              </div>
              <UiButton
                v-if="canViewTemplates || canUpload"
                size="sm"
                variant="secondary"
                :disabled="loadingRemote"
                @click="refreshRemoteData()"
              >
                <RefreshCw class="h-3.5 w-3.5" :class="loadingRemote ? 'animate-spin' : ''" /> 刷新
              </UiButton>
            </div>
          </div>

          <!-- 1. 模板契约（内部表格滚动 + 固定底部分页栏） -->
          <PlatformTemplatesTab
            v-if="activeTab === 'templates'"
            :items="templates"
            :total="templateTotal"
            :page-no="templatePageNo"
            :page-size="TEMPLATE_PAGE_SIZE"
            :has-more="templateHasMore"
            :loading="loadingRemote"
            :keyword="templateKeyword"
            @export-schema="handleExportTemplateSchema"
            @page-change="fetchTemplatePage"
          />

          <!-- 2 & 3. 分片直投 / 错误排障 -->
          <div v-else class="flex-1 overflow-y-auto p-4 text-xs">
            <PlatformTransferTabs
              v-model:channel-code="channelCode"
              v-model:resume-file-id="resumeFileId"
              v-model:confirm-arrival="confirmArrival"
              v-model:error-file-id="errorFileId"
              :mode="activeTab === 'upload' ? 'upload' : 'errors'"
              :current-file-path="currentFilePath"
              :channels="channels"
              :targets="targets"
              :submitting="submitting"
              @start-upload="handleStartChunkUpload"
              @download-errors="handleDownloadErrors"
            />
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>
