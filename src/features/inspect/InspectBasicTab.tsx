import { Check, CheckCircle2, Copy, Download, ExternalLink, Play, ShieldCheck } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { formatBytes, formatDuration } from '@/lib/format'
import type {
  FileInspectReport,
  GzipInspectReport,
  JsonlInspectReport,
  RulesValidateReport,
} from '@/types/toolkit'

const ISSUE_LABELS: Record<string, string> = {
  COLUMN_COUNT_MISMATCH: '列数不匹配',
  FIXED_WIDTH_MISMATCH: '定长不匹配',
  INVALID_UTF8: '非法 UTF-8',
}

function issueLabel(kind: string): string {
  return ISSUE_LABELS[kind] ?? kind
}

export interface InspectBasicTabProps {
  filePath: string
  busy: boolean
  delimiter: string
  csvQuoted: boolean
  fixedWidth: string
  skipHeader: number
  skipFooter: number
  report: FileInspectReport | null
  copiedSha: boolean
  gzipReport: GzipInspectReport | null
  jsonlReport: JsonlInspectReport | null
  rulesReport: RulesValidateReport | null
  amountCol: string
  expectedCount: string
  expectedSum: string
  onDelimiterChange: (value: string) => void
  onCsvQuotedChange: (value: boolean) => void
  onFixedWidthChange: (value: string) => void
  onSkipHeaderChange: (value: number) => void
  onSkipFooterChange: (value: number) => void
  onAmountColChange: (value: string) => void
  onExpectedCountChange: (value: string) => void
  onExpectedSumChange: (value: string) => void
  onRunInspect: () => void
  onRunRulesValidate: () => void
  onCopySha: () => void
  onExportReport: (kind: 'json' | 'md') => void
  onJumpToLine: (lineNumber: number) => void
}

/** 结构预检主视图：基础格式体检、异常行跳转与金额笔数汇总核对。 */
export function InspectBasicTab({
  filePath,
  busy,
  delimiter,
  csvQuoted,
  fixedWidth,
  skipHeader,
  skipFooter,
  report,
  copiedSha,
  gzipReport,
  jsonlReport,
  rulesReport,
  amountCol,
  expectedCount,
  expectedSum,
  onDelimiterChange,
  onCsvQuotedChange,
  onFixedWidthChange,
  onSkipHeaderChange,
  onSkipFooterChange,
  onAmountColChange,
  onExpectedCountChange,
  onExpectedSumChange,
  onRunInspect,
  onRunRulesValidate,
  onCopySha,
  onExportReport,
  onJumpToLine,
}: InspectBasicTabProps) {
  return (
    <>
      {gzipReport && (
        <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div className="mb-2 flex flex-wrap items-center gap-2 text-xs">
            <UiBadge tone={gzipReport.healthy ? 'success' : 'destructive'}>
              {gzipReport.healthy ? '.gz 直检健康' : '.gz 发现异常'}
            </UiBadge>
            <span className="font-mono tabular text-[var(--muted-foreground)]">
              压缩 {formatBytes(gzipReport.compressedBytes)} → 解压{' '}
              {formatBytes(gzipReport.uncompressedBytes)} · {gzipReport.lineCount.toLocaleString()}{' '}
              行
            </span>
          </div>
          <div className="ot-tile font-mono text-[11px] text-[var(--muted-foreground)]">
            <div className="break-all">压缩态 SHA-256: {gzipReport.compressedSha256}</div>
            <div className="break-all">解压态 SHA-256: {gzipReport.uncompressedSha256}</div>
          </div>
        </section>
      )}

      {jsonlReport && (
        <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div className="mb-2 flex flex-wrap items-center gap-2 text-xs">
            <UiBadge tone={jsonlReport.healthy ? 'success' : 'destructive'}>
              {jsonlReport.healthy ? 'JSONL 健康' : `非法 ${jsonlReport.invalidLines} 行`}
            </UiBadge>
            <span className="font-mono tabular text-[var(--muted-foreground)]">
              有效对象 {jsonlReport.validObjects.toLocaleString()} 条 · 顶层字段{' '}
              {jsonlReport.keys.length} 个
            </span>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {jsonlReport.keys.map((key) => (
              <UiBadge key={key.key} tone="neutral">
                {key.key} ({key.dominantType} · {key.presentCount})
              </UiBadge>
            ))}
          </div>
        </section>
      )}

      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              文件格式体检
            </h2>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              快速检查大文件的编码、列数、定长、换行符和文件指纹，大文件也不卡顿
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <UiButton
              variant="primary"
              size="sm"
              className="w-24 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath}
              onClick={onRunInspect}
            >
              <Play className="h-3.5 w-3.5" /> 开始预检
            </UiButton>
            {report && (
              <>
                <UiButton size="sm" onClick={() => onExportReport('md')}>
                  <Download className="h-3.5 w-3.5" /> 导出 MD
                </UiButton>
                <UiButton size="sm" onClick={() => onExportReport('json')}>
                  <Download className="h-3.5 w-3.5" /> 导出 JSON
                </UiButton>
              </>
            )}
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-5">
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>分隔符</span>
            <input
              value={delimiter}
              maxLength={1}
              onChange={(event) => onDelimiterChange(event.target.value)}
              className="ot-input w-full"
              placeholder=","
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>定长字节宽</span>
            <input
              value={fixedWidth}
              onChange={(event) => onFixedWidthChange(event.target.value)}
              className="ot-input w-full"
              placeholder="留空不检"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>跳过表头</span>
            <input
              type="number"
              min="0"
              value={skipHeader}
              onChange={(event) => onSkipHeaderChange(Number(event.target.value) || 0)}
              className="ot-input w-full tabular"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>跳过表尾</span>
            <input
              type="number"
              min="0"
              value={skipFooter}
              onChange={(event) => onSkipFooterChange(Number(event.target.value) || 0)}
              className="ot-input w-full tabular"
            />
          </label>
          <div className="flex items-end">
            <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 text-xs text-[var(--foreground)]">
              <input
                type="checkbox"
                checked={csvQuoted}
                onChange={(event) => onCsvQuotedChange(event.target.checked)}
                className="accent-[var(--primary)]"
              />
              <span>识别带引号字段</span>
            </label>
          </div>
        </div>
      </section>

      {report && (
        <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
            <div className="ot-tile">
              <div className="text-[11px] text-[var(--muted-foreground)]">文件大小</div>
              <div className="mt-1 font-mono text-base font-semibold tabular">
                {formatBytes(report.byteSize)}
              </div>
              <div className="font-mono text-[11px] tabular text-[var(--muted-foreground)]">
                {report.byteSize.toLocaleString()} B
              </div>
            </div>
            <div className="ot-tile">
              <div className="text-[11px] text-[var(--muted-foreground)]">总行数 / 空行</div>
              <div className="mt-1 font-mono text-base font-semibold tabular">
                {report.lineCount.toLocaleString()}
              </div>
              <div className="font-mono text-[11px] tabular text-[var(--muted-foreground)]">
                空行 {report.blankLines.toLocaleString()} · {report.throughputMbS} MB/s
              </div>
            </div>
            <div className="ot-tile">
              <div className="text-[11px] text-[var(--muted-foreground)]">非法 UTF-8 行</div>
              <div
                className={`mt-1 font-mono text-base font-semibold tabular ${
                  report.invalidUtf8Lines > 0 ? 'text-[var(--destructive)]' : ''
                }`}
              >
                {report.invalidUtf8Lines.toLocaleString()}
              </div>
            </div>
            <div className="ot-tile">
              <div className="text-[11px] text-[var(--muted-foreground)]">格式不匹配行</div>
              <div
                className={`mt-1 font-mono text-base font-semibold tabular ${
                  report.formatMismatchLines > 0 ? 'text-[var(--destructive)]' : ''
                }`}
              >
                {report.formatMismatchLines.toLocaleString()}
              </div>
            </div>
          </div>

          <div className="mt-3 flex flex-wrap items-center gap-2">
            <UiBadge tone={report.healthy ? 'success' : 'destructive'}>
              {report.healthy ? '预检健康' : '发现异常'}
            </UiBadge>
            <UiBadge tone={report.hasUtf8Bom ? 'warning' : 'neutral'}>
              {report.hasUtf8Bom ? '含 UTF-8 BOM' : '无 BOM'}
            </UiBadge>
            <UiBadge tone={report.lineEnding === 'MIXED' ? 'warning' : 'neutral'}>
              换行：{report.lineEnding}
            </UiBadge>
            {report.expectedColumns && (
              <UiBadge tone="primary">基准列数：{report.expectedColumns}</UiBadge>
            )}
            <UiBadge tone="neutral"> 耗时 {formatDuration(report.elapsedMs)} </UiBadge>
          </div>

          <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg bg-[var(--muted)] px-3 py-2">
            <span className="break-all font-mono text-xs text-[var(--muted-foreground)]">
              SHA-256: {report.sha256}
            </span>
            <UiButton size="sm" variant="ghost" onClick={onCopySha}>
              {copiedSha ? (
                <Check className="h-3.5 w-3.5 text-[var(--success)]" />
              ) : (
                <Copy className="h-3.5 w-3.5" />
              )}
              <span>{copiedSha ? '已复制' : '复制'}</span>
            </UiButton>
          </div>

          {report.issues.length > 0 ? (
            <div className="mt-3 overflow-x-auto">
              <table className="w-full border-collapse text-left text-xs">
                <thead>
                  <tr className="border-b border-[var(--border)] text-[var(--muted-foreground)]">
                    <th className="whitespace-nowrap py-2 pr-4 font-medium">行号（点击跳转）</th>
                    <th className="whitespace-nowrap py-2 pr-4 font-medium">类型</th>
                    <th className="py-2 font-medium">详情</th>
                  </tr>
                </thead>
                <tbody>
                  {report.issues.map((issue) => (
                    <tr
                      key={`${issue.lineNumber}-${issue.kind}`}
                      className="border-b border-[var(--border)]/60 hover:bg-[var(--muted)]/60"
                    >
                      <td className="py-1.5 pr-4">
                        <button
                          type="button"
                          className="inline-flex items-center gap-1 font-mono tabular text-[var(--primary)] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                          onClick={() => onJumpToLine(issue.lineNumber)}
                        >
                          {issue.lineNumber}
                          <ExternalLink className="h-3 w-3" />
                        </button>
                      </td>
                      <td className="py-1.5 pr-4">
                        <UiBadge tone="destructive" title={issue.kind}>
                          {issueLabel(issue.kind)}
                        </UiBadge>
                      </td>
                      <td className="py-1.5">{issue.detail}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <div className="mt-3 inline-flex items-center gap-1.5 text-xs text-[var(--success)]">
              <CheckCircle2 className="h-4 w-4" /> 未发现 UTF-8 编码或列数/定长格式异常。
            </div>
          )}
        </section>
      )}

      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="mb-3.5 flex items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
              金额与笔数汇总核对
            </h2>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              精确累加每一笔金额，核对明细总条数与总金额（无小数误差）
            </p>
          </div>
          <UiButton
            size="sm"
            className="w-24 shrink-0 whitespace-nowrap"
            disabled={busy || !filePath}
            onClick={onRunRulesValidate}
          >
            <ShieldCheck className="h-3.5 w-3.5" /> 开始核对
          </UiButton>
        </div>
        <div className="grid grid-cols-1 gap-3 @2xl:grid-cols-3">
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>金额列位置（从 0 开始）</span>
            <input
              value={amountCol}
              onChange={(event) => onAmountColChange(event.target.value)}
              className="ot-input w-full"
              placeholder="例如 3"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>预期总笔数（选填）</span>
            <input
              value={expectedCount}
              onChange={(event) => onExpectedCountChange(event.target.value)}
              className="ot-input w-full"
              placeholder="例如 100000"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--muted-foreground)]">
            <span>预期总金额（选填）</span>
            <input
              value={expectedSum}
              onChange={(event) => onExpectedSumChange(event.target.value)}
              className="ot-input w-full"
              placeholder="例如 12345.67"
            />
          </label>
        </div>
        {rulesReport && (
          <div className="mt-3 flex flex-wrap items-center gap-2 text-xs">
            <UiBadge tone={rulesReport.passed ? 'success' : 'destructive'}>
              {rulesReport.passed ? '汇总核对通过' : '汇总核对不通过'}
            </UiBadge>
            <span className="font-mono tabular text-[var(--muted-foreground)]">
              明细笔数：{rulesReport.dataRecords.toLocaleString()}
            </span>
            {rulesReport.amountSum && (
              <span className="font-mono tabular text-[var(--foreground)]">
                精确累加和：{rulesReport.amountSum}
              </span>
            )}
          </div>
        )}
      </section>
    </>
  )
}
