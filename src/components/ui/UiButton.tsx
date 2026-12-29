import type { ButtonHTMLAttributes } from 'react'

import { cn } from '@/lib/utils'

export type UiButtonVariant = 'primary' | 'secondary' | 'ghost' | 'destructive'
export type UiButtonSize = 'sm' | 'md'

export interface UiButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: UiButtonVariant
  size?: UiButtonSize
}

export function UiButton({
  variant = 'secondary',
  size = 'md',
  className,
  type = 'button',
  ...props
}: UiButtonProps) {
  return (
    <button
      type={type}
      className={cn(
        'inline-flex shrink-0 cursor-pointer items-center justify-center gap-1.5 whitespace-nowrap rounded-lg border text-xs font-medium transition active:scale-[0.98] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/45 disabled:pointer-events-none disabled:border-[var(--border)] disabled:bg-[var(--muted)]/45 disabled:text-[var(--muted-foreground)] disabled:shadow-none disabled:opacity-55',
        // 2 档统一尺寸：sm (28px, 卡片/工具栏紧凑) · md (32px, 弹窗/主提交)
        size === 'sm' ? 'h-7 min-w-7 px-2.5' : 'h-8 min-w-8 px-3.5',
        // 4 类语义变体：primary（柔和淡蓝主按钮）· secondary（卡片描边次按钮）· ghost（轻量无框）· destructive（淡红危险）
        variant === 'primary' &&
          'border-[var(--primary)]/30 bg-[var(--primary)]/10 text-[var(--primary)] hover:border-[var(--primary)]/45 hover:bg-[var(--primary)]/16',
        variant === 'secondary' &&
          'border-[var(--border)] bg-[var(--card)] text-[var(--foreground)]/90 shadow-2xs hover:bg-[var(--muted)]/75 hover:text-[var(--foreground)]',
        variant === 'ghost' &&
          'border-transparent bg-transparent text-[var(--muted-foreground)] hover:bg-[var(--muted)]/70 hover:text-[var(--foreground)]',
        variant === 'destructive' &&
          'border-[var(--destructive)]/30 bg-[var(--destructive)]/10 text-[var(--destructive)] hover:border-[var(--destructive)]/45 hover:bg-[var(--destructive)]/16 focus-visible:ring-[var(--destructive)]/45',
        className,
      )}
      {...props}
    />
  )
}
