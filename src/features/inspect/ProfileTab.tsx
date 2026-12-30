import { AlertTriangle, BarChart3, Download } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import {
  describeProfileTruncation,
  getProfileOmittedColumns,
  isProfileReportTruncated,
} from '@/lib/fileTemplate'
import { formatDuration } from '@/lib/format'
import type { FileProfileReport } from '@/types/toolkit'

export interface ProfileTabProps {
  filePath: string
  busy: boolean
  profileTopK: number
  profileReport: FileProfileReport | null
  onTopKChange: (value: number) => void
  onRunProfile: () => void
  onExportTemplateFromProfile: () => void
}

/** 列级数据画像页签：展示空值率、长度范围、数值统计与 Top-K 取值。 */
export function ProfileTab({
  filePath,
  busy,
  profileTopK,
  profileReport,
  onTopKChange,
  onRunProfile,
  onExportTemplateFromProfile,
}: ProfileTabProps) {
  const isTruncated = profileReport ? isProfileReportTruncated(profileReport) : false
  const omittedCount = profileReport ? getProfileOmittedColumns(profileReport) : 0
  const truncatedHeadersCount = profileReport?.truncatedHeaders ?? 0
  const truncationSummary =
    profileReport && isTruncated ? describeProfileTruncation(profileReport) : ''
  const exportDisabledTitle = isTruncated
    ? `列级画像已截断（${truncationSummary}），已禁用导出不完整的 FileTemplate 草案`
    : undefined

  return (
    <div className="flex flex-col gap-4">
      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              各列数据统计概览
            </h2>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              快速查看每一列的空值比例、内容长度、数值大小合计以及最常出现的值
            </p>
          </div>
          <div className="flex items-center gap-2">
            <label className="inline-flex items-center gap-1.5 text-xs text-[var(--muted-foreground)]">
              <span>展示前几项</span>
              <input
                type="number"
                min="1"
                max="20"
                value={profileTopK}
                onChange={(event) => onTopKChange(Number(event.target.value) || 1)}
                className="ot-input h-7 w-16 tabular"
              />
            </label>
            <UiButton
              variant="primary"
              size="sm"
              className="w-24 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath}
              onClick={onRunProfile}
            >
              <BarChart3 className="h-3.5 w-3.5" /> 开始统计
            </UiButton>
            {profileReport && (
              <span className="inline-flex" title={exportDisabledTitle}>
                <UiButton
                  size="sm"
                  disabled={isTruncated}
                  title={exportDisabledTitle}
                  onClick={onExportTemplateFromProfile}
                >
                  <Download className="h-3.5 w-3.5" /> 导出模板草案
                </UiButton>
              </span>
            )}
          </div>
        </div>

        {profileReport && (
          <div className="overflow-x-auto">
            {isTruncated && (
              <div
                role="alert"
                className="mb-3 flex flex-wrap items-center gap-2 rounded-lg border border-[var(--warning)]/35 bg-[var(--warning)]/10 px-3 py-2 text-xs text-[var(--foreground)]"
              >
                <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[var(--warning)]" />
                <UiBadge tone="warning">画像已截断</UiBadge>
                <span className="text-[11px] leading-relaxed text-[var(--foreground)]">
                  {omittedCount > 0 && (
                    <>
                      仅统计前{' '}
                      <span className="font-mono font-medium tabular">
                        {profileReport.columns.length} / {profileReport.columnCount}
                      </span>{' '}
                      列（已省略{' '}
                      <span className="font-mono font-medium tabular">{omittedCount}</span> 列）
                    </>
                  )}
                  {omittedCount > 0 && truncatedHeadersCount > 0 && '，'}
                  {truncatedHeadersCount > 0 && (
                    <>
                      含{' '}
                      <span className="font-mono font-medium tabular">{truncatedHeadersCount}</span>{' '}
                      个超长表头已截断
                    </>
                  )}
                  ；已禁用导出 FileTemplate 草案，避免生成不完整结构。
                </span>
              </div>
            )}
            <div className="mb-2 font-mono text-[11px] tabular text-[var(--muted-foreground)]">
              已统计 {profileReport.totalRows.toLocaleString()} 行 ·{' '}
              {isTruncated && omittedCount > 0
                ? `${profileReport.columns.length} / ${profileReport.columnCount} 列`
                : `${profileReport.columnCount} 列`}{' '}
              · 耗时 {formatDuration(profileReport.elapsedMs)}
            </div>
            <table className="w-full border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-[var(--border)] text-[var(--muted-foreground)]">
                  <th className="py-2 pr-3 font-medium">列</th>
                  <th className="py-2 pr-3 font-medium">空值比例</th>
                  <th className="py-2 pr-3 font-medium">内容长度</th>
                  <th className="py-2 pr-3 font-medium">数值范围 / 合计</th>
                  <th className="py-2 font-medium">常见取值</th>
                </tr>
              </thead>
              <tbody>
                {profileReport.columns.map((column) => (
                  <tr key={column.columnIndex} className="border-b border-[var(--border)]/60">
                    <td className="whitespace-nowrap py-2 pr-3 font-mono font-medium">
                      #{column.columnIndex} {column.name}
                    </td>
                    <td className="whitespace-nowrap py-2 pr-3 font-mono tabular">
                      <UiBadge tone={column.emptyRate > 0 ? 'warning' : 'success'}>
                        {column.emptyRate}% ({column.emptyCount})
                      </UiBadge>
                    </td>
                    <td className="whitespace-nowrap py-2 pr-3 font-mono tabular">
                      {column.minByteLen} ~ {column.maxByteLen} B
                    </td>
                    <td className="whitespace-nowrap py-2 pr-3 font-mono tabular text-[var(--muted-foreground)]">
                      {column.numericSum ? (
                        <>
                          {column.numericMin} ~ {column.numericMax} (Σ {column.numericSum})
                        </>
                      ) : (
                        '-'
                      )}
                    </td>
                    <td className="py-2">
                      <div className="flex flex-wrap gap-1">
                        {column.topValues.map((topValue) => (
                          <UiBadge key={topValue.value} tone="neutral">
                            {topValue.value} ×{topValue.count}
                          </UiBadge>
                        ))}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  )
}
