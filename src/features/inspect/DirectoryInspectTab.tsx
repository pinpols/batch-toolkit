import { Download, FolderSearch } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { formatBytes } from '@/lib/format'
import type { DirectoryInspectReport } from '@/types/toolkit'

export interface DirectoryInspectTabProps {
  busy: boolean
  dirReport: DirectoryInspectReport | null
  onRunDirectoryInspect: () => void
  onExportDirectoryMarkdown: () => void
}

/** 目录批量巡检页签：展示整目录健康度摘要与单文件明细。 */
export function DirectoryInspectTab({
  busy,
  dirReport,
  onRunDirectoryInspect,
  onExportDirectoryMarkdown,
}: DirectoryInspectTabProps) {
  return (
    <div className="flex flex-col gap-4">
      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              整目录批量检查
            </h2>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              一次检查文件夹内所有数据文件（自动跳过 .chk），生成健康度汇总并导出报告
            </p>
          </div>
          <div className="flex gap-2">
            <UiButton
              variant="primary"
              size="sm"
              className="w-28 shrink-0 whitespace-nowrap"
              disabled={busy}
              onClick={onRunDirectoryInspect}
            >
              <FolderSearch className="h-3.5 w-3.5" /> 选择目录
            </UiButton>
            {dirReport && (
              <UiButton size="sm" onClick={onExportDirectoryMarkdown}>
                <Download className="h-3.5 w-3.5" /> 导出 MD
              </UiButton>
            )}
          </div>
        </div>

        {dirReport && (
          <div className="flex flex-col gap-3">
            <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
              <div className="ot-tile">
                <div className="text-[11px] text-[var(--muted-foreground)]">文件总数</div>
                <div className="mt-1 font-mono text-base font-semibold tabular">
                  {dirReport.totalFiles}
                </div>
              </div>
              <div className="ot-tile">
                <div className="text-[11px] text-[var(--muted-foreground)]">健康文件</div>
                <div className="mt-1 font-mono text-base font-semibold tabular text-[var(--success)]">
                  {dirReport.healthyFiles}
                </div>
              </div>
              <div className="ot-tile">
                <div className="text-[11px] text-[var(--muted-foreground)]">异常文件</div>
                <div
                  className={`mt-1 font-mono text-base font-semibold tabular ${
                    dirReport.unhealthyFiles > 0 ? 'text-[var(--destructive)]' : ''
                  }`}
                >
                  {dirReport.unhealthyFiles}
                </div>
              </div>
              <div className="ot-tile">
                <div className="text-[11px] text-[var(--muted-foreground)]">总体积 / 总行数</div>
                <div className="mt-1 font-mono text-sm font-semibold tabular">
                  {formatBytes(dirReport.totalBytes)} · {dirReport.totalLines.toLocaleString()}
                </div>
              </div>
            </div>

            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-[var(--border)] text-[var(--muted-foreground)]">
                    <th className="py-2 pr-3 font-medium">文件名</th>
                    <th className="py-2 pr-3 font-medium">大小</th>
                    <th className="py-2 pr-3 font-medium">行数</th>
                    <th className="py-2 pr-3 font-medium">换行</th>
                    <th className="py-2 font-medium">状态</th>
                  </tr>
                </thead>
                <tbody>
                  {dirReport.items.map((item) => (
                    <tr key={item.filePath} className="border-b border-[var(--border)]/60">
                      <td className="py-1.5 pr-3 font-mono">{item.fileName}</td>
                      <td className="py-1.5 pr-3 font-mono tabular">
                        {formatBytes(item.byteSize)}
                      </td>
                      <td className="py-1.5 pr-3 font-mono tabular">
                        {item.lineCount.toLocaleString()}
                      </td>
                      <td className="py-1.5 pr-3 font-mono">{item.lineEnding}</td>
                      <td className="py-1.5">
                        <UiBadge tone={item.healthy ? 'success' : 'destructive'}>
                          {item.healthy
                            ? '健康'
                            : `异常 (${item.invalidUtf8Lines + item.formatMismatchLines})`}
                        </UiBadge>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </section>
    </div>
  )
}
