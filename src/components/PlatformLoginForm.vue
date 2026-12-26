<script setup lang="ts">
import { ArrowLeft, Cloud, ShieldCheck } from 'lucide-vue-next'

import UiButton from '@/components/ui/UiButton.vue'

defineProps<{
  submitting: boolean
  hasSavedPassword: boolean
  mfaChallengeId: string | null
  mfaUsername: string | null
}>()

const baseUrl = defineModel<string>('baseUrl', { required: true })
const username = defineModel<string>('username', { required: true })
const password = defineModel<string>('password', { required: true })
const rememberPassword = defineModel<boolean>('rememberPassword', { required: true })
const mfaCode = defineModel<string>('mfaCode', { required: true })
const trustDevice = defineModel<boolean>('trustDevice', { required: true })

const emit = defineEmits<{
  submit: []
  submitMfa: []
  cancelMfa: []
  clearSaved: []
  rememberChange: []
}>()
</script>

<template>
  <!-- 二步验证（TOTP 动态码 / 恢复码 + 信任此设备） -->
  <div v-if="mfaChallengeId" class="flex flex-col gap-3.5 p-4 text-xs">
    <div
      class="flex items-start gap-2.5 rounded-xl border border-[var(--primary)]/25 bg-[var(--primary)]/8 px-3 py-2.5 text-[11px] leading-relaxed text-[var(--foreground)]"
    >
      <ShieldCheck class="mt-0.5 h-4 w-4 shrink-0 text-[var(--primary)]" />
      <div>
        账号 <span class="font-mono font-semibold">{{ mfaUsername || username }}</span>
        已启用多因素认证，请输入身份验证器中的 6 位动态验证码，或输入一次性恢复码完成登录。
      </div>
    </div>

    <label class="flex flex-col gap-1">
      <span class="text-[11px] font-medium text-[var(--muted-foreground)]">
        动态验证码 / 恢复码
      </span>
      <input
        v-model="mfaCode"
        type="text"
        inputmode="text"
        autocomplete="one-time-code"
        maxlength="32"
        placeholder="6 位数字动态码，或恢复码"
        class="ot-input font-mono tracking-widest"
        @keydown.enter="emit('submitMfa')"
      />
    </label>

    <div class="flex items-center justify-between gap-3 pt-1">
      <label
        class="inline-flex cursor-pointer items-center gap-1.5 text-[11px] text-[var(--muted-foreground)] select-none"
      >
        <input v-model="trustDevice" type="checkbox" class="rounded" />
        <span>信任此设备（免重复验证，存入钥匙串）</span>
      </label>
      <div class="flex items-center gap-2">
        <UiButton size="sm" variant="ghost" :disabled="submitting" @click="emit('cancelMfa')">
          <ArrowLeft class="h-3.5 w-3.5" /> 返回
        </UiButton>
        <UiButton variant="primary" :disabled="submitting" @click="emit('submitMfa')">
          <ShieldCheck class="h-3.5 w-3.5" /> {{ submitting ? '验证中…' : '完成验证' }}
        </UiButton>
      </div>
    </div>
  </div>

  <!-- 账号密码登录 -->
  <div v-else class="flex flex-col gap-3.5 p-4 text-xs">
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
            @keydown.enter="emit('submit')"
          />
        </label>
      </div>
    </div>
    <div class="flex items-center justify-between gap-3 pt-1">
      <div class="flex items-center gap-2 text-[11px] text-[var(--muted-foreground)]">
        <label class="inline-flex cursor-pointer items-center gap-1.5 select-none">
          <input
            v-model="rememberPassword"
            type="checkbox"
            class="rounded"
            @change="emit('rememberChange')"
          />
          <span>记住密码（系统钥匙串）</span>
        </label>
        <button
          v-if="hasSavedPassword"
          type="button"
          class="cursor-pointer text-[var(--muted-foreground)] underline underline-offset-2 transition hover:text-[var(--foreground)]"
          @click="emit('clearSaved')"
        >
          清除
        </button>
      </div>
      <UiButton variant="primary" :disabled="submitting" @click="emit('submit')">
        <Cloud class="h-3.5 w-3.5" /> {{ submitting ? '连接中…' : '登录连接' }}
      </UiButton>
    </div>
  </div>
</template>
