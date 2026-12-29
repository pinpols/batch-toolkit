import { Sparkles } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'

export interface EmptyWorkbenchStateProps {
  dragging?: boolean
  title?: string
  description?: string
  onPickFile: () => void
  onGoMock: () => void
}

export function EmptyWorkbenchState({
  dragging = false,
  title,
  description,
  onPickFile,
  onGoMock,
}: EmptyWorkbenchStateProps) {
  return (
    <section
      className={`group flex flex-1 cursor-pointer flex-col items-center justify-center rounded-xl border border-dashed px-6 py-10 text-center transition duration-150 ${
        dragging
          ? 'border-[var(--primary)] bg-[var(--primary)]/8'
          : 'border-[var(--border)] bg-[var(--card)]/55 hover:border-[var(--primary)]/50 hover:bg-[var(--card)]/90'
      }`}
      onClick={onPickFile}
    >
      <img
        src="/icons/otter-empty.png"
        alt="OttoK 空态引导"
        className="h-24 w-24 rounded-2xl object-contain transition duration-200 group-hover:scale-[1.03]"
      />
      <h3 className="mt-3 text-sm font-semibold tracking-tight text-[var(--foreground)]">
        {dragging ? '松开鼠标即可打开文件' : title || '把文件拖到这里，或单击打开'}
      </h3>
      <p className="mt-1.5 max-w-sm text-balance text-xs leading-relaxed text-[var(--muted-foreground)]">
        {description ||
          '支持 10GB+ 超大 CSV、定长文本、.gz 压缩包与 .chk 校验文件，全程在本地处理、数据不上传。'}
      </p>
      <div
        className="mt-4 flex flex-wrap items-center justify-center gap-2"
        onClick={(event) => event.stopPropagation()}
      >
        <UiButton variant="secondary" size="sm" onClick={onGoMock}>
          <Sparkles className="h-3.5 w-3.5" /> 没有测试文件？先生成一份样本
        </UiButton>
      </div>
    </section>
  )
}
