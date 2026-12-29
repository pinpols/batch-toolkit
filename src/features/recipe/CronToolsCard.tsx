import { useState } from 'react'
import { AlertTriangle, CheckCircle2, Clock, Plus, Trash2 } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import {
  detectWindowOverlaps,
  evaluateCronExpression,
  timeToMinutes,
  type BatchWindowItem,
} from '@/lib/cron'

const CRON_PRESETS = [
  { label: '每天 02:30', expr: '0 30 2 * * ?' },
  { label: '每 15 分钟', expr: '0 */15 * * * ?' },
  { label: '工作日 08:00', expr: '0 0 8 * * 1-5' },
  { label: '每月 1 日 01:00', expr: '0 0 1 1 * ?' },
]

const INITIAL_WINDOWS: BatchWindowItem[] = [
  { id: 'w1', name: '日终清算入库', start: '23:00', end: '01:30' },
  { id: 'w2', name: '对账核对作业', start: '01:00', end: '03:00' },
  { id: 'w3', name: '清晨报表导出', start: '05:00', end: '06:30' },
]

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

/** 离线运维小工具：Cron 触发时间推演、批处理时间窗口重叠检测与 24 小时时间轴。 */
export function CronToolsCard() {
  const [cronExpr, setCronExpr] = useState('0 30 2 * * ?')
  const [previewCount, setPreviewCount] = useState(4)
  const [windows, setWindows] = useState<BatchWindowItem[]>(INITIAL_WINDOWS)

  const cronResult = evaluateCronExpression(cronExpr, previewCount)
  const overlaps = detectWindowOverlaps(windows)

  function addWindow() {
    setWindows((prev) => [
      ...prev,
      {
        id: `w-${Date.now()}`,
        name: `批处理窗口 ${prev.length + 1}`,
        start: '03:30',
        end: '04:30',
      },
    ])
  }

  function removeWindow(id: string) {
    setWindows((prev) => (prev.length <= 1 ? prev : prev.filter((w) => w.id !== id)))
  }

  function updateWindow(
    id: string,
    patch: Partial<Pick<BatchWindowItem, 'name' | 'start' | 'end'>>,
  ) {
    setWindows((prev) => prev.map((w) => (w.id === id ? { ...w, ...patch } : w)))
  }

  return (
    <div className="flex flex-col gap-2.5">
      {/* 1. Cron 表达式离线推演 */}
      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-3">
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)]/60 pb-2">
          <div className="flex items-center gap-2">
            <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              Cron 定时推演
            </h2>
            {cronResult.valid && <UiBadge tone="success">{cronResult.description}</UiBadge>}
          </div>
          <div className="flex flex-wrap gap-1">
            {CRON_PRESETS.map((preset) => (
              <UiButton
                key={preset.expr}
                size="sm"
                variant={cronExpr.trim() === preset.expr ? 'primary' : 'secondary'}
                onClick={() => setCronExpr(preset.expr)}
              >
                {preset.label}
              </UiButton>
            ))}
          </div>
        </div>

        <div className="grid grid-cols-1 gap-2 @2xl:grid-cols-4">
          <label className="flex items-center gap-2 text-xs text-[var(--muted-foreground)] @2xl:col-span-3">
            <span className="shrink-0">表达式</span>
            <input
              value={cronExpr}
              onChange={(event) => setCronExpr(event.target.value)}
              className="ot-input h-7 flex-1"
              placeholder="例如 0 30 2 * * ?"
            />
          </label>
          <label className="flex items-center gap-2 text-xs text-[var(--muted-foreground)]">
            <span className="shrink-0">次数</span>
            <input
              type="number"
              min="1"
              max="20"
              value={previewCount}
              onChange={(event) => setPreviewCount(Number(event.target.value) || 0)}
              className="ot-input h-7 flex-1 tabular"
            />
          </label>
        </div>

        <div className="mt-2">
          {!cronResult.valid ? (
            <div className="flex items-center gap-2 rounded-lg border border-[var(--destructive)]/30 bg-[var(--destructive)]/10 px-3 py-1.5 text-xs text-[var(--destructive)]">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
              <span>{cronResult.error}</span>
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-1.5 @xl:grid-cols-2 @3xl:grid-cols-4">
              {cronResult.nextRuns.map((time, idx) => (
                <div
                  key={time}
                  className="flex items-center gap-2 rounded-lg border border-[var(--border)]/70 bg-[var(--canvas)]/60 px-2.5 py-1 font-mono text-[11px] tabular"
                >
                  <span className="text-[var(--muted-foreground)]">#{idx + 1}</span>
                  <span className="text-[var(--foreground)]">{time}</span>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      {/* 2. 批处理时间窗口重叠检测 */}
      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-3">
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)]/60 pb-2">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              批处理时间窗口重叠检查
            </h2>
            {overlaps.length === 0 ? (
              <UiBadge tone="success">
                <CheckCircle2 className="h-3 w-3" /> 无冲突
              </UiBadge>
            ) : (
              <UiBadge tone="warning">
                <Clock className="h-3 w-3" /> {overlaps.length} 处重叠
              </UiBadge>
            )}
          </div>
          <UiButton size="sm" onClick={addWindow}>
            <Plus className="h-3.5 w-3.5" /> 添加窗口
          </UiButton>
        </div>

        <div className="flex flex-col gap-1.5">
          <div className="hidden grid-cols-[1fr_6.5rem_6.5rem_1.75rem] gap-2 px-0.5 text-[11px] text-[var(--muted-foreground)] sm:grid">
            <span>窗口名称</span>
            <span>开始时间</span>
            <span>结束时间</span>
            <span />
          </div>
          {windows.map((w) => (
            <div
              key={w.id}
              className="grid grid-cols-1 items-center gap-2 sm:grid-cols-[1fr_6.5rem_6.5rem_1.75rem]"
            >
              <input
                value={w.name}
                onChange={(event) => updateWindow(w.id, { name: event.target.value })}
                className="ot-input h-7 w-full"
                placeholder="窗口名称"
                aria-label="窗口名称"
              />
              <input
                value={w.start}
                onChange={(event) => updateWindow(w.id, { start: event.target.value })}
                className="ot-input h-7 w-full tabular"
                placeholder="HH:mm"
                aria-label="开始时间"
              />
              <input
                value={w.end}
                onChange={(event) => updateWindow(w.id, { end: event.target.value })}
                className="ot-input h-7 w-full tabular"
                placeholder="HH:mm"
                aria-label="结束时间"
              />
              <button
                type="button"
                className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--destructive)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 disabled:opacity-30"
                disabled={windows.length <= 1}
                title="删除窗口"
                aria-label="删除窗口"
                onClick={() => removeWindow(w.id)}
              >
                <Trash2 className="h-3.5 w-3.5" />
              </button>
            </div>
          ))}
        </div>

        {/* 24 小时可视化时间轴 */}
        <div className="mt-2 flex flex-col gap-1 rounded-lg border border-[var(--border)]/70 bg-[var(--canvas)]/60 px-2.5 py-1.5">
          <div className="flex justify-between font-mono text-[11px] tabular text-[var(--muted-foreground)]">
            <span>00:00</span>
            <span>06:00</span>
            <span>12:00</span>
            <span>18:00</span>
            <span>24:00</span>
          </div>
          {windows.map((w) => (
            <div key={`${w.id}-bar`} className="flex items-center gap-2 text-[11px]">
              <span className="w-28 shrink-0 truncate text-[var(--muted-foreground)]">
                {w.name}
              </span>
              <div className="relative h-2.5 flex-1 overflow-hidden rounded-full bg-[var(--muted)]">
                {windowBarSegments(w).map((seg, sIdx) => (
                  <div
                    key={sIdx}
                    className="absolute top-0 h-full rounded-full bg-[var(--primary)]/75"
                    style={{ left: `${seg.leftPct}%`, width: `${Math.max(1.2, seg.widthPct)}%` }}
                  />
                ))}
              </div>
            </div>
          ))}
        </div>

        {overlaps.length > 0 && (
          <div className="mt-1.5 flex flex-wrap items-center gap-2 text-[11px]">
            {overlaps.map((ov, idx) => (
              <span key={idx} className="font-mono text-[var(--warning)]">
                「{ov.a}」与「{ov.b}」重叠 {ov.rangeText}（{ov.overlapMinutes} 分钟）
              </span>
            ))}
          </div>
        )}
      </section>
    </div>
  )
}
