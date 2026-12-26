<script setup lang="ts">
import { computed, ref } from 'vue'
import { AlertTriangle, CheckCircle2, Clock, Plus, Trash2 } from 'lucide-vue-next'

import UiBadge from '@/components/ui/UiBadge.vue'
import UiButton from '@/components/ui/UiButton.vue'
import {
  detectWindowOverlaps,
  evaluateCronExpression,
  timeToMinutes,
  type BatchWindowItem,
} from '@/lib/cron'

const cronExpr = ref('0 30 2 * * ?')
const previewCount = ref(8)

const CRON_PRESETS = [
  { label: '每天 02:30', expr: '0 30 2 * * ?' },
  { label: '每 15 分钟', expr: '0 */15 * * * ?' },
  { label: '工作日 08:00', expr: '0 0 8 * * 1-5' },
  { label: '每月 1 日 01:00', expr: '0 0 1 1 * ?' },
]

const cronResult = computed(() => evaluateCronExpression(cronExpr.value, previewCount.value))

const windows = ref<BatchWindowItem[]>([
  { id: 'w1', name: '日终清算入库', start: '23:00', end: '01:30' },
  { id: 'w2', name: '对账核对作业', start: '01:00', end: '03:00' },
  { id: 'w3', name: '清晨报表导出', start: '05:00', end: '06:30' },
])

const overlaps = computed(() => detectWindowOverlaps(windows.value))

function addWindow() {
  windows.value.push({
    id: `w-${Date.now()}`,
    name: `批处理窗口 ${windows.value.length + 1}`,
    start: '03:30',
    end: '04:30',
  })
}

function removeWindow(id: string) {
  if (windows.value.length <= 1) return
  windows.value = windows.value.filter((w) => w.id !== id)
}

function windowBarSegments(w: BatchWindowItem): Array<{ leftPct: number; widthPct: number }> {
  const s = timeToMinutes(w.start)
  const e = timeToMinutes(w.end)
  if (s === null || e === null || s === e) return []
  if (s < e) {
    return [{ leftPct: (s / 1440) * 100, widthPct: ((e - s) / 1440) * 100 }]
  }
  return [
    { leftPct: (s / 1440) * 100, widthPct: ((1440 - s) / 1440) * 100 },
    { leftPct: 0, widthPct: (e / 1440) * 100 },
  ]
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- 1. Cron 表达式离线推演 -->
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div
        class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
      >
        <div>
          <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
            Cron 定时表达式推演
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            支持 5 位标准 Cron 与 6 位 Spring/Quartz Cron，纯本地实时计算未来触发时间
          </p>
        </div>
        <div class="flex flex-wrap gap-1.5">
          <UiButton
            v-for="p in CRON_PRESETS"
            :key="p.expr"
            size="sm"
            :variant="cronExpr.trim() === p.expr ? 'primary' : 'secondary'"
            @click="cronExpr = p.expr"
          >
            {{ p.label }}
          </UiButton>
        </div>
      </div>

      <div class="grid grid-cols-1 gap-3 sm:grid-cols-4">
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)] sm:col-span-3">
          <span>Cron 表达式</span>
          <input v-model="cronExpr" class="ot-input w-full" placeholder="例如 0 30 2 * * ?" />
        </label>
        <label class="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
          <span>预览次数</span>
          <input
            v-model.number="previewCount"
            type="number"
            min="1"
            max="20"
            class="ot-input w-full tabular"
          />
        </label>
      </div>

      <div class="mt-3">
        <div
          v-if="!cronResult.valid"
          class="flex items-center gap-2 rounded-lg border border-[var(--destructive)]/30 bg-[var(--destructive)]/10 px-3 py-2 text-xs text-[var(--destructive)]"
        >
          <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
          <span>{{ cronResult.error }}</span>
        </div>
        <div v-else class="flex flex-col gap-2.5">
          <div class="flex items-center gap-2 text-xs">
            <UiBadge tone="success">表达式合法</UiBadge>
            <span class="font-medium text-[var(--foreground)]">{{ cronResult.description }}</span>
          </div>
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-2 lg:grid-cols-4">
            <div
              v-for="(t, idx) in cronResult.nextRuns"
              :key="t"
              class="ot-tile flex items-center gap-2 !py-2 font-mono text-[11px] tabular"
            >
              <span class="text-[var(--muted-foreground)]">#{{ idx + 1 }}</span>
              <span class="text-[var(--foreground)]">{{ t }}</span>
            </div>
          </div>
        </div>
      </div>
    </section>

    <!-- 2. 批处理时间窗口重叠检测 -->
    <section class="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
      <div
        class="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3"
      >
        <div>
          <h2 class="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
            批处理时间窗口重叠检查
          </h2>
          <p class="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
            填写各批次作业运行时间段（支持跨午夜如 23:00 ~ 01:30），自动排查冲突窗口
          </p>
        </div>
        <UiButton size="sm" @click="addWindow"> <Plus class="h-3.5 w-3.5" /> 添加窗口 </UiButton>
      </div>

      <div class="flex flex-col gap-2">
        <div
          class="hidden grid-cols-[1fr_6.5rem_6.5rem_1.75rem] gap-2 px-0.5 text-[11px] text-[var(--muted-foreground)] sm:grid"
        >
          <span>窗口名称</span>
          <span>开始时间</span>
          <span>结束时间</span>
          <span />
        </div>
        <div
          v-for="w in windows"
          :key="w.id"
          class="grid grid-cols-1 items-center gap-2 sm:grid-cols-[1fr_6.5rem_6.5rem_1.75rem]"
        >
          <input v-model="w.name" class="ot-input w-full" placeholder="窗口名称" />
          <input v-model="w.start" class="ot-input w-full tabular" placeholder="HH:mm" />
          <input v-model="w.end" class="ot-input w-full tabular" placeholder="HH:mm" />
          <button
            type="button"
            class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--destructive)] disabled:opacity-30"
            :disabled="windows.length <= 1"
            title="删除窗口"
            @click="removeWindow(w.id)"
          >
            <Trash2 class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <!-- 24 小时可视化时间轴 -->
      <div class="ot-tile mt-3.5 flex flex-col gap-2">
        <div
          class="flex justify-between font-mono text-[11px] tabular text-[var(--muted-foreground)]"
        >
          <span>00:00</span>
          <span>06:00</span>
          <span>12:00</span>
          <span>18:00</span>
          <span>24:00</span>
        </div>
        <div v-for="w in windows" :key="`${w.id}-bar`" class="flex items-center gap-2 text-[11px]">
          <span class="w-28 shrink-0 truncate text-[var(--muted-foreground)]">{{ w.name }}</span>
          <div class="relative h-3 flex-1 overflow-hidden rounded-full bg-[var(--muted)]">
            <div
              v-for="(seg, sIdx) in windowBarSegments(w)"
              :key="sIdx"
              class="absolute top-0 h-full rounded-full bg-[var(--primary)]/75"
              :style="{ left: `${seg.leftPct}%`, width: `${Math.max(1.2, seg.widthPct)}%` }"
            />
          </div>
        </div>
      </div>

      <div class="mt-3 flex flex-wrap items-center gap-2 text-xs">
        <template v-if="overlaps.length === 0">
          <UiBadge tone="success"> <CheckCircle2 class="h-3 w-3" /> 无时间重叠冲突 </UiBadge>
        </template>
        <template v-else>
          <UiBadge tone="warning">
            <Clock class="h-3 w-3" /> 发现 {{ overlaps.length }} 处窗口重叠
          </UiBadge>
          <span
            v-for="(ov, idx) in overlaps"
            :key="idx"
            class="font-mono text-[11px] text-[var(--warning)]"
          >
            「{{ ov.a }}」与「{{ ov.b }}」重叠 {{ ov.rangeText }}（{{ ov.overlapMinutes }} 分钟）
          </span>
        </template>
      </div>
    </section>
  </div>
</template>
