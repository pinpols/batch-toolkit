import { ChevronLeft, ChevronRight, PanelLeft, Search } from 'lucide-react'

export interface WindowNavControlsProps {
  sidebarOpen: boolean
  canGoBack: boolean
  canGoForward: boolean
  onToggleSidebar: () => void
  onGoBack: () => void
  onGoForward: () => void
  onOpenPalette: () => void
}

/** 常驻顶栏导航组：侧栏折叠 + 后退/前进 + 命令搜索，固定在红绿灯右侧 82px、中轴 24px。 */
export function WindowNavControls({
  sidebarOpen,
  canGoBack,
  canGoForward,
  onToggleSidebar,
  onGoBack,
  onGoForward,
  onOpenPalette,
}: WindowNavControlsProps) {
  return (
    <div className="absolute left-[82px] top-[10px] z-20 flex items-center gap-0.5">
      <button
        type="button"
        className="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        data-tip={sidebarOpen ? '收起侧栏 ⌘\\' : '展开侧栏 ⌘\\'}
        aria-label={sidebarOpen ? '收起侧栏' : '展开侧栏'}
        onClick={onToggleSidebar}
      >
        <PanelLeft className="h-[15px] w-[15px]" strokeWidth={1.5} />
      </button>
      <button
        type="button"
        disabled={!canGoBack}
        className="ot-tip inline-flex h-7 w-6 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] disabled:pointer-events-none disabled:opacity-35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        data-tip={canGoBack ? '后退' : undefined}
        aria-label="后退"
        onClick={onGoBack}
      >
        <ChevronLeft className="h-[15px] w-[15px]" strokeWidth={1.6} />
      </button>
      <button
        type="button"
        disabled={!canGoForward}
        className="ot-tip inline-flex h-7 w-6 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] disabled:pointer-events-none disabled:opacity-35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        data-tip={canGoForward ? '前进' : undefined}
        aria-label="前进"
        onClick={onGoForward}
      >
        <ChevronRight className="h-[15px] w-[15px]" strokeWidth={1.6} />
      </button>
      <button
        type="button"
        className="ot-tip ml-0.5 inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition-colors hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
        data-tip="命令面板 ⌘K"
        aria-label="命令面板"
        onClick={onOpenPalette}
      >
        <Search className="h-[15px] w-[15px]" strokeWidth={1.5} />
      </button>
    </div>
  )
}
