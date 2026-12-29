import { Download, FileCode2, FolderOpen, Play } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import type { SchemaValidateReport } from '@/types/toolkit'

export interface SchemaContractTabProps {
  filePath: string
  busy: boolean
  schemaJson: string
  schemaReport: SchemaValidateReport | null
  trailerEnabled: boolean
  trailerCountCol: string
  trailerAmountCol: string
  onSchemaJsonChange: (value: string) => void
  onTrailerEnabledChange: (value: boolean) => void
  onTrailerCountColChange: (value: string) => void
  onTrailerAmountColChange: (value: string) => void
  onImportSchema: () => void
  onRunValidate: () => void
  onInferSchema: () => void
  onLoadTenantPreset: () => void
  onExportSchema: () => void
  onExportTemplateFromSchema: () => void
}

/** 规则模板与尾标契约页签：导入/推导 schema、配置尾标、执行校验并导出模板。 */
export function SchemaContractTab({
  filePath,
  busy,
  schemaJson,
  schemaReport,
  trailerEnabled,
  trailerCountCol,
  trailerAmountCol,
  onSchemaJsonChange,
  onTrailerEnabledChange,
  onTrailerCountColChange,
  onTrailerAmountColChange,
  onImportSchema,
  onRunValidate,
  onInferSchema,
  onLoadTenantPreset,
  onExportSchema,
  onExportTemplateFromSchema,
}: SchemaContractTabProps) {
  const hasSchema = Boolean(schemaJson.trim())
  return (
    <div className="flex flex-col gap-4">
      <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
        <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)]/60 pb-3">
          <div>
            <div className="flex items-center gap-2">
              <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                按规则模板核对
              </h2>
              <UiBadge tone="primary">规则模板 v1</UiBadge>
            </div>
            <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
              导入或按表头自动生成字段规则，一键检查全文件，并可自动核对末行汇总
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <UiButton size="sm" onClick={onImportSchema}>
              <FolderOpen className="h-3.5 w-3.5" /> 导入规则
            </UiButton>
            <UiButton
              variant="primary"
              size="sm"
              className="w-24 shrink-0 whitespace-nowrap"
              disabled={busy || !filePath || !hasSchema}
              onClick={onRunValidate}
            >
              <Play className="h-3.5 w-3.5" /> 开始核对
            </UiButton>
          </div>
        </div>

        <div className="mb-3 flex flex-wrap items-center gap-3 text-xs">
          <label className="inline-flex h-8 cursor-pointer items-center gap-1.5">
            <input
              type="checkbox"
              checked={trailerEnabled}
              onChange={(event) => onTrailerEnabledChange(event.target.checked)}
              className="accent-[var(--primary)]"
            />
            <span>自动读取文件末行的总笔数与总金额</span>
          </label>
          {trailerEnabled && (
            <>
              <label className="inline-flex items-center gap-1.5 text-[var(--muted-foreground)]">
                <span>笔数列</span>
                <input
                  value={trailerCountCol}
                  onChange={(event) => onTrailerCountColChange(event.target.value)}
                  className="ot-input w-16 tabular"
                />
              </label>
              <label className="inline-flex items-center gap-1.5 text-[var(--muted-foreground)]">
                <span>金额列</span>
                <input
                  value={trailerAmountCol}
                  onChange={(event) => onTrailerAmountColChange(event.target.value)}
                  className="ot-input w-16 tabular"
                />
              </label>
            </>
          )}
        </div>

        <textarea
          value={schemaJson}
          onChange={(event) => onSchemaJsonChange(event.target.value)}
          rows={8}
          className="w-full rounded-lg border border-[var(--border)] bg-[var(--canvas)]/70 p-3 font-mono text-xs text-[var(--foreground)] focus-visible:border-[var(--primary)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/30"
          placeholder='点击"按表头生成"或"导入规则"加载字段核对模板…'
        />

        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)]/50 pt-3 text-xs">
          <div className="flex flex-wrap gap-1.5">
            <UiButton size="sm" variant="ghost" disabled={!filePath} onClick={onInferSchema}>
              <FileCode2 className="h-3.5 w-3.5" /> 按表头生成
            </UiButton>
            <UiButton size="sm" variant="ghost" onClick={onLoadTenantPreset}>
              配置包模板
            </UiButton>
          </div>
          <div className="flex flex-wrap gap-1.5">
            <UiButton size="sm" variant="ghost" disabled={!hasSchema} onClick={onExportSchema}>
              <Download className="h-3.5 w-3.5" /> 保存规则
            </UiButton>
            <UiButton
              size="sm"
              variant="ghost"
              disabled={!hasSchema}
              onClick={onExportTemplateFromSchema}
            >
              导出模板草案
            </UiButton>
          </div>
        </div>
      </section>

      {schemaReport && (
        <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <UiBadge tone={schemaReport.rulesReport.passed ? 'success' : 'destructive'}>
              {schemaReport.rulesReport.passed ? '契约校验通过' : '存在违规项'}
            </UiBadge>
            <span className="font-mono tabular text-[var(--muted-foreground)]">
              明细 {schemaReport.rulesReport.dataRecords.toLocaleString()} 条 · 违规{' '}
              {schemaReport.rulesReport.violationCount} 处
            </span>
            {schemaReport.extractedTrailerCount != null && (
              <span className="font-mono tabular">
                尾标笔数 {schemaReport.extractedTrailerCount}
              </span>
            )}
            {schemaReport.extractedTrailerAmount && (
              <span className="font-mono tabular">
                尾标金额 {schemaReport.extractedTrailerAmount}
              </span>
            )}
          </div>
        </section>
      )}
    </div>
  )
}
