import { ChevronLeft, ChevronRight, FileCode2 } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import type { PlatformFileTemplateSummary } from '@/types/toolkit'

export interface PlatformTemplatesTabProps {
  items: PlatformFileTemplateSummary[]
  total: number
  pageNo: number
  pageSize: number
  hasMore: boolean
  loading: boolean
  keyword: string
  onExportSchema: (tpl: PlatformFileTemplateSummary) => void
  onPageChange: (pageNo: number) => void
}

function formatDelimiterLabel(raw: string): string {
  if (raw === '\t') return 'TAB'
  if (raw === ' ') return 'SPACE'
  return raw ? `"${raw}"` : '定长'
}

export function PlatformTemplatesTab({
  items,
  total,
  pageNo,
  pageSize,
  hasMore,
  loading,
  keyword,
  onExportSchema,
  onPageChange,
}: PlatformTemplatesTabProps) {
  const totalPages = Math.max(1, Math.ceil(total / Math.max(1, pageSize)))
  const canPrev = pageNo > 1 && !loading
  const canNext = (hasMore || pageNo < totalPages) && !loading

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* 仅表格容器内部上下滚动，顶部工具栏与底部分页栏固定不动 */}
      <div className="flex min-h-0 flex-1 flex-col px-4 py-3">
        {items.length === 0 ? (
          <div className="flex flex-1 items-center justify-center rounded-xl border border-[var(--border)]/75 bg-[var(--canvas)]/45 py-12 text-xs text-[var(--muted-foreground)]">
            {loading
              ? '正在拉取平台文件模板…'
              : keyword.trim()
                ? `未找到匹配「${keyword.trim()}」的文件模板`
                : '当前租户暂无可用文件模板'}
          </div>
        ) : (
          <div className="min-h-0 flex-1 divide-y divide-[var(--border)]/65 overflow-y-auto rounded-xl border border-[var(--border)]/75 bg-[var(--canvas)]/45">
            {items.map((tpl) => {
              const matchedDeepLink =
                Boolean(keyword.trim()) &&
                tpl.templateCode.trim().toLowerCase() === keyword.trim().toLowerCase()
              return (
                <div
                  key={tpl.id}
                  data-selected={matchedDeepLink ? 'true' : undefined}
                  className={
                    matchedDeepLink
                      ? 'group flex items-center justify-between gap-3 bg-[var(--primary)]/8 px-3.5 py-2.5 ring-1 ring-inset ring-[var(--primary)]/35 transition-colors'
                      : 'group flex items-center justify-between gap-3 px-3.5 py-2.5 transition-colors hover:bg-[var(--muted)]/40'
                  }
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span
                        className="truncate text-[13px] font-medium text-[var(--foreground)]"
                        title={tpl.templateName || tpl.templateCode}
                      >
                        {tpl.templateName || tpl.templateCode}
                      </span>
                      {matchedDeepLink && (
                        <UiBadge tone="success" className="shrink-0 whitespace-nowrap text-[11px]">
                          已定位
                        </UiBadge>
                      )}
                      <UiBadge
                        tone="primary"
                        className="shrink-0 whitespace-nowrap font-mono text-[11px]"
                      >
                        {tpl.charset} · {formatDelimiterLabel(tpl.delimiter)}
                      </UiBadge>
                    </div>
                    <div className="mt-1 flex items-center gap-2 text-[11px] text-[var(--muted-foreground)]">
                      <span className="shrink-0 rounded bg-[var(--muted)]/75 px-1.5 py-0.5 font-mono text-[11px] text-[var(--foreground)]/80">
                        {tpl.templateCode}
                      </span>
                      {tpl.description && (
                        <span className="truncate" title={tpl.description}>
                          {tpl.description}
                        </span>
                      )}
                    </div>
                  </div>

                  <button
                    type="button"
                    className="inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--primary)] focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 focus-visible:outline-none"
                    title="导出本地契约 (.ottok-schema.json)"
                    aria-label="导出本地契约"
                    onClick={() => onExportSchema(tpl)}
                  >
                    <FileCode2 className="h-4 w-4" />
                  </button>
                </div>
              )
            })}
          </div>
        )}
      </div>

      {total > 0 && (
        <div className="flex shrink-0 items-center justify-between border-t border-[var(--border)]/65 px-4 py-2.5 text-[11px] text-[var(--muted-foreground)]">
          <span className="tabular font-mono">
            共 {total} 条 · 第 {pageNo} / {totalPages} 页
          </span>
          {totalPages > 1 && (
            <div className="flex items-center gap-1.5">
              <UiButton
                size="sm"
                variant="secondary"
                disabled={!canPrev}
                onClick={() => onPageChange(pageNo - 1)}
              >
                <ChevronLeft className="h-3.5 w-3.5" /> 上一页
              </UiButton>
              <UiButton
                size="sm"
                variant="secondary"
                disabled={!canNext}
                onClick={() => onPageChange(pageNo + 1)}
              >
                下一页 <ChevronRight className="h-3.5 w-3.5" />
              </UiButton>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
