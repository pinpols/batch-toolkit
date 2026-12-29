import { ArrowRight, CheckCircle2, FileText } from 'lucide-react'

import type { RecipeRunReport, RecipeStep } from '@/types/toolkit'

export interface RecipeFlowPreviewProps {
  steps: RecipeStep[]
  stepLabels: Record<RecipeStep['kind'], string>
  report: RecipeRunReport | null
}

/** 流水线步骤预览：串联输入文件与各处理步骤，并标出已执行成功的步骤。 */
export function RecipeFlowPreview({ steps, stepLabels, report }: RecipeFlowPreviewProps) {
  return (
    <div className="flex flex-wrap items-center gap-1.5 rounded-lg border border-[var(--border)]/70 bg-[var(--canvas)]/60 px-2.5 py-1.5">
      <div className="inline-flex items-center gap-1 rounded-md border border-[var(--border)] bg-[var(--card)] px-2 py-1 text-[11px] font-medium text-[var(--foreground)]">
        <FileText className="h-3 w-3 text-[var(--primary)]" />
        <span>输入文件</span>
      </div>

      {steps.map((step, idx) => (
        <div key={`${step.kind}-${idx}`} className="contents">
          <ArrowRight className="h-3 w-3 shrink-0 text-[var(--muted-foreground)]/65" />
          <div
            className={`inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-medium transition ${
              report?.stepResults[idx]
                ? 'border-[var(--success)]/40 bg-[var(--success)]/10 text-[var(--success)]'
                : 'border-[var(--border)] bg-[var(--card)] text-[var(--foreground)]'
            }`}
          >
            {report?.stepResults[idx] ? (
              <CheckCircle2 className="h-3 w-3 shrink-0" />
            ) : (
              <span className="inline-flex h-4 w-4 items-center justify-center rounded-full bg-[var(--primary)]/14 font-mono text-[11px] text-[var(--primary)]">
                {idx + 1}
              </span>
            )}
            <span>{stepLabels[step.kind].split('（')[0]}</span>
          </div>
        </div>
      ))}
    </div>
  )
}
