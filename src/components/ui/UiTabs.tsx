export interface UiTabItem<K extends string = string> {
  id: K
  label: string
}

export interface UiTabsProps<T extends string> {
  value: T
  items: readonly UiTabItem<T>[]
  onChange: (value: T) => void
  ariaLabel?: string
}

export function UiTabs<T extends string>({ value, items, onChange, ariaLabel }: UiTabsProps<T>) {
  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      className="inline-flex w-fit flex-wrap items-center gap-0.5 rounded-lg bg-[var(--muted)] p-0.5 text-xs"
    >
      {items.map((item) => (
        <button
          key={item.id}
          type="button"
          role="tab"
          aria-selected={value === item.id}
          className={`inline-flex h-7 cursor-pointer items-center rounded-md px-3 text-xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
            value === item.id
              ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-2xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
          }`}
          onClick={() => onChange(item.id)}
        >
          {item.label}
        </button>
      ))}
    </div>
  )
}
