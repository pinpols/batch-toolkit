<script setup lang="ts">
import { Cloud } from 'lucide-vue-next'

import UiButton from '@/components/ui/UiButton.vue'

defineProps<{
  submitting: boolean
  hasSavedPassword: boolean
}>()

const baseUrl = defineModel<string>('baseUrl', { required: true })
const username = defineModel<string>('username', { required: true })
const password = defineModel<string>('password', { required: true })
const rememberPassword = defineModel<boolean>('rememberPassword', { required: true })

const emit = defineEmits<{
  submit: []
  clearSaved: []
  rememberChange: []
}>()
</script>

<template>
  <div class="flex flex-col gap-3.5 p-4 text-xs">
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
