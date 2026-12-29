import type { HTMLAttributes } from 'react'

import { cn } from '@/lib/utils'

export interface UiBadgeProps extends HTMLAttributes<HTMLSpanElement> {
  tone?: 'neutral' | 'primary' | 'success' | 'warning' | 'destructive'
}

export function UiBadge({ tone = 'neutral', className, ...props }: UiBadgeProps) {
  return (
    <span
      className={cn(
        'inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md px-2 py-0.5 text-[11px] font-medium',
        tone === 'neutral' && 'bg-[var(--muted)] text-[var(--muted-foreground)]',
        tone === 'primary' && 'bg-[var(--primary)]/12 text-[var(--primary)]',
        tone === 'success' && 'bg-[var(--success)]/12 text-[var(--success)]',
        tone === 'warning' && 'bg-[var(--warning)]/14 text-[var(--warning)]',
        tone === 'destructive' && 'bg-[var(--destructive)]/12 text-[var(--destructive)]',
        className,
      )}
      {...props}
    />
  )
}
