<script setup lang="ts">
import { Download, UploadCloud } from 'lucide-vue-next'

import UiButton from '@/components/ui/UiButton.vue'
import type { PlatformChannelSummary, PlatformUploadTarget } from '@/types/toolkit'

defineProps<{
  mode: 'upload' | 'errors'
  currentFilePath: string
  channels: PlatformChannelSummary[]
  targets: PlatformUploadTarget[]
  submitting: boolean
  uploading?: boolean
}>()

const channelCode = defineModel<string>('channelCode', { required: true })
const resumeFileId = defineModel<string>('resumeFileId', { required: true })
const confirmArrival = defineModel<boolean>('confirmArrival', { required: true })
const errorFileId = defineModel<string>('errorFileId', { required: true })

const emit = defineEmits<{
  startUpload: []
  downloadErrors: []
}>()
</script>

<template>
  <!-- 流式分片直投 -->
  <div v-if="mode === 'upload'" class="flex flex-col gap-3.5">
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
        :disabled="!currentFilePath || uploading"
        @click="emit('startUpload')"
      >
        <UploadCloud class="h-3.5 w-3.5" /> 开始 4 MiB 流式分片直投
      </UiButton>
    </div>
  </div>

  <!-- 平台失败错误行拉取 -->
  <div v-else class="flex flex-col gap-3.5">
    <div class="text-[var(--muted-foreground)]">
      输入平台批处理中报错的 <code class="font-mono">fileId</code>，一键流式下载错误记录 CSV
      到本地，并自动在 OttoK 中打开用于检索与坏行修复。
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
          @keydown.enter="emit('downloadErrors')"
        />
      </label>
      <UiButton variant="primary" :disabled="submitting" @click="emit('downloadErrors')">
        <Download class="h-3.5 w-3.5" /> 拉取并打开排障
      </UiButton>
    </div>
  </div>
</template>
