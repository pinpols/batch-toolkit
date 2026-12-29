<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { Cloud, LogOut, RefreshCw, Search, X } from 'lucide-vue-next'

import PlatformLoginForm from '@/components/PlatformLoginForm.vue'
import PlatformTemplatesTab from '@/components/PlatformTemplatesTab.vue'
import PlatformTransferTabs from '@/components/PlatformTransferTabs.vue'
import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import UiTabs from '@/components/ui/UiTabs.vue'
import {
  formatPlatformUserLabel,
  resolvePlatformRoleAccess,
  usePlatformCredentials,
} from '@/composables/usePlatformCredentials'
import { platformListUploadTargets, platformLogout } from '@/lib/ipc'
import { platformListTemplates, platformListTenants, platformSwitchTenant } from '@/lib/ipcOps'
import {
  exportPlatformTemplateSchema,
  runPlatformChunkUpload,
  runPlatformErrorDownload,
} from '@/lib/platformActions'
import type {
  DeepLinkPayload,
  PlatformChannelSummary,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
  PlatformTenantSummary,
  PlatformUploadTarget,
  TaskOutcome,
  TaskProgress,
} from '@/types/toolkit'

const props = defineProps<{
  open: boolean
  status: PlatformSessionStatus
  currentFilePath: string
  deepLink?: DeepLinkPayload | null
  uploading?: boolean
}>()

const emit = defineEmits<{
  close: []
  statusChange: [status: PlatformSessionStatus]
  openLocalFile: [path: string]
  taskStart: [taskId: string, label: string, inputPath?: string | null]
  taskProgress: [taskId: string, progress: TaskProgress]
  taskEnd: [taskId: string, outcome?: TaskOutcome]
  notify: [kind: 'info' | 'error', message: string]
}>()

const activeTab = ref<'templates' | 'upload' | 'errors'>('templates')
const {
  baseUrl,
  username,
  password,
  rememberPassword,
  hasSavedPassword,
  mfaChallengeId,
  mfaUsername,
  mfaCode,
  trustDevice,
  persistRememberChoice,
  resetMfaState,
  cancelMfa,
  hydrateSavedPassword,
  clearSavedPassword,
  submitCredentials,
  submitMfa,
} = usePlatformCredentials()
const submitting = ref(false)
const localUploading = ref(false)
const isUploadBusy = computed(() => Boolean(props.uploading || localUploading.value))
const inlineFeedback = ref<{ kind: 'info' | 'error'; text: string } | null>(null)

const tenants = ref<PlatformTenantSummary[]>([])
const switchingTenant = ref(false)

const access = computed(() => resolvePlatformRoleAccess(props.status, tenants.value.length))
const isSystemTenant = computed(() => access.value.isSystemTenant)
const canSwitchTenant = computed(() => access.value.canSwitchTenant)
const canViewTemplates = computed(() => access.value.canViewTemplates)
const canUpload = computed(() => access.value.canUpload)
const visibleTabs = computed(() => access.value.visibleTabs)
const roleHint = computed(() => access.value.roleHint)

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
let remoteReqSeq = 0

function clearTenantScopedData() {
  if (searchTimer) {
    clearTimeout(searchTimer)
    searchTimer = null
  }
  templates.value = []
  templateTotal.value = 0
  templatePageNo.value = 1
  templateHasMore.value = false
  targets.value = []
  channels.value = []
  channelCode.value = ''
  resumeFileId.value = ''
  errorFileId.value = ''
  inlineFeedback.value = null
}

const channelCode = ref('')
const resumeFileId = ref('')
const confirmArrival = ref(true)
const errorFileId = ref('')

async function handleClearSavedPassword() {
  await clearSavedPassword()
  inlineFeedback.value = { kind: 'info', text: '已从系统钥匙串清除该账号的保存密码与可信设备令牌' }
}

async function handleCancelMfa() {
  inlineFeedback.value = null
  await cancelMfa()
}

function applyAuthenticatedOutcome(session: PlatformSessionStatus, mustChangePassword: boolean) {
  inlineFeedback.value = mustChangePassword
    ? { kind: 'info', text: '平台提示当前密码需要更新，建议尽快在 Web 控制台修改密码。' }
    : null
  emit('statusChange', session)
  void refreshRemoteData(session)
}

async function handleLogin() {
  inlineFeedback.value = null
  submitting.value = true
  try {
    const outcome = await submitCredentials()
    if (outcome) {
      applyAuthenticatedOutcome(outcome.session, outcome.mustChangePassword)
    }
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: e instanceof Error ? e.message : String(e) }
  } finally {
    submitting.value = false
  }
}

async function handleVerifyMfa() {
  inlineFeedback.value = null
  submitting.value = true
  try {
    const outcome = await submitMfa()
    if (outcome) {
      applyAuthenticatedOutcome(outcome.session, outcome.mustChangePassword)
    }
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: e instanceof Error ? e.message : String(e) }
  } finally {
    submitting.value = false
  }
}

async function handleLogout() {
  inlineFeedback.value = null
  remoteReqSeq += 1
  submitting.value = true
  try {
    const next = await platformLogout()
    tenants.value = []
    clearTenantScopedData()
    templateKeyword.value = ''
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
    // 切换租户后立即清空旧租户缓存数据，避免刷新失败或异步乱序时残留展示旧租户内容
    remoteReqSeq += 1
    clearTenantScopedData()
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
  const reqSeq = ++remoteReqSeq
  const expectedTenant = props.status.tenantId ?? null
  const expectedUser = props.status.username ?? null
  loadingRemote.value = true
  if (inlineFeedback.value?.kind === 'error') {
    inlineFeedback.value = null
  }
  try {
    const page = await platformListTemplates(templateKeyword.value, pageNo, TEMPLATE_PAGE_SIZE)
    if (
      reqSeq !== remoteReqSeq ||
      !props.status.connected ||
      (props.status.tenantId ?? null) !== expectedTenant ||
      (props.status.username ?? null) !== expectedUser
    ) {
      return
    }
    templates.value = page.items
    templateTotal.value = page.total
    templatePageNo.value = page.pageNo
    templateHasMore.value = page.hasMore
  } catch (e) {
    if (reqSeq === remoteReqSeq) {
      inlineFeedback.value = { kind: 'error', text: String(e) }
    }
  } finally {
    if (reqSeq === remoteReqSeq) loadingRemote.value = false
  }
}

function scheduleTemplateSearch() {
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => void fetchTemplatePage(1), 260)
}

function clearTemplateSearch() {
  if (searchTimer) clearTimeout(searchTimer)
  templateKeyword.value = ''
  void fetchTemplatePage(1)
}

onBeforeUnmount(() => searchTimer && clearTimeout(searchTimer))

async function refreshRemoteData(overrideStatus?: PlatformSessionStatus, loadTenants = true) {
  let current = overrideStatus ?? props.status
  if (!current.connected) return
  const reqSeq = ++remoteReqSeq
  const auths = new Set(current.authorities ?? [])
  const allowSwitch = auths.has('ROLE_ADMIN') || auths.has('ROLE_AUDITOR')
  loadingRemote.value = true
  if (inlineFeedback.value?.kind === 'error') {
    inlineFeedback.value = null
  }
  try {
    if (allowSwitch && loadTenants) {
      const tenantList = await platformListTenants()
      if (reqSeq !== remoteReqSeq) return
      tenants.value = tenantList
      // 平台超管/审计首次登录后自动切到第一个启用中的业务租户，避免停留在空 system 作用域
      if (!current.tenantId || current.tenantId === 'system') {
        const firstBiz =
          tenantList.find((t) => t.tenantId !== 'system' && t.status === 'ACTIVE') ??
          tenantList.find((t) => t.tenantId !== 'system')
        if (firstBiz) {
          current = await platformSwitchTenant(firstBiz.tenantId)
          if (reqSeq !== remoteReqSeq) return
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
    if (reqSeq !== remoteReqSeq) return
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
    if (reqSeq === remoteReqSeq) {
      inlineFeedback.value = { kind: 'error', text: String(e) }
    }
  } finally {
    if (reqSeq === remoteReqSeq) {
      loadingRemote.value = false
    }
  }
}

async function handleExportTemplateSchema(tpl: PlatformFileTemplateSummary) {
  inlineFeedback.value = null
  try {
    const msg = await exportPlatformTemplateSchema(tpl)
    if (msg) inlineFeedback.value = { kind: 'info', text: msg }
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: String(e) }
  }
}

async function handleStartChunkUpload() {
  inlineFeedback.value = null
  const validationError = await runPlatformChunkUpload({
    currentFilePath: props.currentFilePath,
    channelCode: channelCode.value,
    resumeFileId: resumeFileId.value,
    confirmArrival: confirmArrival.value,
    uploading: isUploadBusy.value,
    onStart: (taskId, label, inputPath) => {
      localUploading.value = true
      emit('taskStart', taskId, label, inputPath)
      emit('close')
    },
    onProgress: (taskId, p) => emit('taskProgress', taskId, p),
    onNotify: (kind, message) => emit('notify', kind, message),
    onEnd: (taskId, outcome) => {
      localUploading.value = false
      emit('taskEnd', taskId, outcome)
    },
  })
  if (validationError) {
    inlineFeedback.value = { kind: 'error', text: validationError }
  }
}

async function handleDownloadErrors() {
  inlineFeedback.value = null
  submitting.value = true
  try {
    const res = await runPlatformErrorDownload(errorFileId.value)
    if (!res) return
    emit('notify', 'info', res.message)
    emit('openLocalFile', res.savedPath)
    emit('close')
  } catch (e) {
    inlineFeedback.value = { kind: 'error', text: e instanceof Error ? e.message : String(e) }
  } finally {
    submitting.value = false
  }
}

// 合并 open 与 deepLink 监听，避免深链打开弹窗时重复读取系统钥匙串，同时保留凭据隔离与乱序保护
watch(
  () => [props.open, props.deepLink] as const,
  ([isOpen, link], prev) => {
    const wasOpen = prev?.[0] ?? false
    const prevLink = prev?.[1]
    let serverChanged = false
    if (link && link !== prevLink) {
      const nextServer = link.server?.trim()
      if (nextServer && nextServer !== baseUrl.value.trim()) {
        baseUrl.value = nextServer
        serverChanged = true
      }
      if (link.channelCode) channelCode.value = link.channelCode
      if (link.fileId) errorFileId.value = String(link.fileId)
      if (link.action === 'upload') activeTab.value = 'upload'
      else if (link.action === 'errors') activeTab.value = 'errors'
      else if (link.action === 'template') activeTab.value = 'templates'
    }
    if (!isOpen) return
    const justOpened = !wasOpen
    if (justOpened) inlineFeedback.value = null
    if (props.status.connected) {
      if (justOpened && templates.value.length === 0) void refreshRemoteData()
    } else if (justOpened || serverChanged) {
      if (justOpened) resetMfaState()
      void hydrateSavedPassword()
    }
  },
  { immediate: true },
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
              {{ status.connected ? formatPlatformUserLabel(status, ' @ ') || '已连接' : '未连接' }}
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

        <!-- 未连接：可选登录表单（支持 TOTP MFA 二步验证 + 可信设备） -->
        <PlatformLoginForm
          v-if="!status.connected"
          v-model:base-url="baseUrl"
          v-model:username="username"
          v-model:password="password"
          v-model:remember-password="rememberPassword"
          v-model:mfa-code="mfaCode"
          v-model:trust-device="trustDevice"
          :submitting="submitting"
          :has-saved-password="hasSavedPassword"
          :mfa-challenge-id="mfaChallengeId"
          :mfa-username="mfaUsername"
          @submit="handleLogin"
          @submit-mfa="handleVerifyMfa"
          @cancel-mfa="handleCancelMfa"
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
              :uploading="isUploadBusy"
              @start-upload="handleStartChunkUpload"
              @download-errors="handleDownloadErrors"
            />
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>
