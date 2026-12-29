import { useMemo, useState } from 'react'
import {
  FileSearch,
  FolderOpen,
  FolderPen,
  GitCompareArrows,
  History,
  type LucideIcon,
  Moon,
  PanelLeft,
  ScanSearch,
  Scissors,
  ScrollText,
  Search,
  ShieldCheck,
  Sparkles,
  Sun,
  Workflow,
} from 'lucide-react'

import type { WorkbenchModule } from '@/types/toolkit'

export interface PaletteAction {
  id: string
  group: string
  label: string
  hint?: string
  shortcut?: string
  icon: LucideIcon
  run: () => void
}

export interface CommandPaletteProps {
  open: boolean
  isDark: boolean
  recentFiles: string[]
  onClose: () => void
  onSelectModule: (module: WorkbenchModule) => void
  onPickFile: () => void
  onSelectRecent: (path: string) => void
  onToggleSidebar: () => void
  onToggleTheme: () => void
}

function buildActions({
  isDark,
  recentFiles,
  onSelectModule,
  onPickFile,
  onSelectRecent,
  onToggleSidebar,
  onToggleTheme,
}: Omit<CommandPaletteProps, 'open' | 'onClose'>): PaletteAction[] {
  const base: PaletteAction[] = [
    {
      id: 'mod-inspect',
      group: '功能模块',
      label: '文件预检',
      hint: '格式体检、规则模板、列级统计、整目录检查',
      shortcut: '⌘1',
      icon: ScanSearch,
      run: () => onSelectModule('inspect'),
    },
    {
      id: 'mod-sidecar',
      group: '功能模块',
      label: '清单验签',
      hint: '.chk 校验清单生成、核验与目录批量检查',
      shortcut: '⌘2',
      icon: ShieldCheck,
      run: () => onSelectModule('sidecar'),
    },
    {
      id: 'mod-explore',
      group: '功能模块',
      label: '浏览检索',
      hint: '大文件秒开跳行、跳到末尾、定长标尺、全文搜索',
      shortcut: '⌘3',
      icon: FileSearch,
      run: () => onSelectModule('explore'),
    },
    {
      id: 'mod-transform',
      group: '功能模块',
      label: '清洗转码',
      hint: '异常行分离、清理 BOM/换行、拆合并、编码转换、.gz 压解压',
      shortcut: '⌘4',
      icon: Scissors,
      run: () => onSelectModule('transform'),
    },
    {
      id: 'mod-reconcile',
      group: '功能模块',
      label: '离线对账',
      hint: '双文件主键对比、跳过列与金额误差核对',
      shortcut: '⌘5',
      icon: GitCompareArrows,
      run: () => onSelectModule('reconcile'),
    },
    {
      id: 'mod-maskmock',
      group: '功能模块',
      label: '脱敏造数',
      hint: '本地隐私脱敏、审计摘要导出与测试样本生成',
      shortcut: '⌘6',
      icon: Sparkles,
      run: () => onSelectModule('maskMock'),
    },
    {
      id: 'mod-recipe',
      group: '功能模块',
      label: '流程编排 & 定时推演',
      hint: '多步自动处理流程与 Cron / 批处理窗口推演',
      shortcut: '⌘7',
      icon: Workflow,
      run: () => onSelectModule('recipe'),
    },
    {
      id: 'mod-logops',
      group: '功能模块',
      label: '大日志分析',
      hint: '分钟级 ERROR 尖峰、多行异常栈 TOP-N、时间窗二分切片与 TraceId 抽丝',
      shortcut: '⌘8',
      icon: ScrollText,
      run: () => onSelectModule('logOps'),
    },
    {
      id: 'mod-rename',
      group: '功能模块',
      label: '批量重命名',
      hint: '批量模板/正则重命名、Dry-Run 冲突预览与一键撤销',
      shortcut: '⌘9',
      icon: FolderPen,
      run: () => onSelectModule('rename'),
    },
    {
      id: 'act-open',
      group: '快捷操作',
      label: '打开本地文件',
      hint: '选择 CSV、定长、.gz、JSONL 或 .chk 文件',
      shortcut: '⌘O',
      icon: FolderOpen,
      run: onPickFile,
    },
    {
      id: 'act-theme',
      group: '快捷操作',
      label: isDark ? '切换为明亮模式' : '切换为暗黑模式',
      shortcut: '⌘⇧D',
      icon: isDark ? Sun : Moon,
      run: onToggleTheme,
    },
    {
      id: 'act-sidebar',
      group: '快捷操作',
      label: '收起 / 展开左侧导航栏',
      shortcut: '⌘\\',
      icon: PanelLeft,
      run: onToggleSidebar,
    },
  ]

  const recents: PaletteAction[] = recentFiles.map((path, idx) => ({
    id: `recent-${idx}`,
    group: '最近打开的文件',
    label: path.split(/[\\/]/).pop() || path,
    hint: path,
    icon: History,
    run: () => onSelectRecent(path),
  }))

  return [...base, ...recents]
}

function CommandPaletteDialog({
  isDark,
  recentFiles,
  onClose,
  onSelectModule,
  onPickFile,
  onSelectRecent,
  onToggleSidebar,
  onToggleTheme,
}: Omit<CommandPaletteProps, 'open'>) {
  const [query, setQuery] = useState('')
  const [activeIndex, setActiveIndex] = useState(0)

  const allActions = useMemo(
    () =>
      buildActions({
        isDark,
        recentFiles,
        onSelectModule,
        onPickFile,
        onSelectRecent,
        onToggleSidebar,
        onToggleTheme,
      }),
    [
      isDark,
      recentFiles,
      onSelectModule,
      onPickFile,
      onSelectRecent,
      onToggleSidebar,
      onToggleTheme,
    ],
  )

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q) return allActions
    return allActions.filter(
      (a) =>
        a.label.toLowerCase().includes(q) ||
        (a.hint && a.hint.toLowerCase().includes(q)) ||
        a.group.toLowerCase().includes(q),
    )
  }, [allActions, query])

  const safeActiveIndex = filtered.length === 0 ? 0 : Math.min(activeIndex, filtered.length - 1)

  function handleQueryChange(next: string) {
    setQuery(next)
    setActiveIndex(0)
  }

  function executeItem(item: PaletteAction) {
    onClose()
    item.run()
  }

  function handleKeydown(event: React.KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      onClose()
    } else if (event.key === 'ArrowDown') {
      event.preventDefault()
      if (filtered.length > 0) {
        setActiveIndex((safeActiveIndex + 1) % filtered.length)
      }
    } else if (event.key === 'ArrowUp') {
      event.preventDefault()
      if (filtered.length > 0) {
        setActiveIndex((safeActiveIndex - 1 + filtered.length) % filtered.length)
      }
    } else if (event.key === 'Enter') {
      event.preventDefault()
      const target = filtered[safeActiveIndex]
      if (target) executeItem(target)
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/35 px-4 pt-20 backdrop-blur-xs"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div
        className="w-full max-w-lg overflow-hidden rounded-2xl border border-[var(--border)] bg-[var(--card)] shadow-2xl"
        onKeyDown={handleKeydown}
      >
        <div className="flex items-center gap-2.5 border-b border-[var(--border)] px-3.5 py-2.5">
          <Search className="h-4 w-4 shrink-0 text-[var(--muted-foreground)]" />
          <input
            autoFocus
            type="text"
            value={query}
            onChange={(event) => handleQueryChange(event.target.value)}
            className="flex-1 rounded-md bg-transparent px-1 py-0.5 text-xs text-[var(--foreground)] placeholder:text-[var(--muted-foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/30"
            placeholder="搜索功能、快捷操作或最近打开的文件…"
          />
          <kbd className="rounded border border-[var(--border)] bg-[var(--muted)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--muted-foreground)]">
            Esc
          </kbd>
        </div>

        <div className="max-h-80 overflow-y-auto p-1.5">
          {filtered.length === 0 ? (
            <div className="py-8 text-center text-xs text-[var(--muted-foreground)]">
              没有找到匹配的命令或文件
            </div>
          ) : (
            filtered.map((item, idx) => {
              const Icon = item.icon
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`flex w-full cursor-pointer items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left transition ${
                    idx === safeActiveIndex
                      ? 'bg-[var(--muted)] text-[var(--foreground)]'
                      : 'text-[var(--foreground)]/85 hover:bg-[var(--muted)]/60'
                  }`}
                  onMouseEnter={() => setActiveIndex(idx)}
                  onClick={() => executeItem(item)}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-[var(--primary)]/12 text-[var(--primary)]">
                      <Icon className="h-3.5 w-3.5" />
                    </span>
                    <div className="min-w-0">
                      <div className="truncate text-xs font-medium">{item.label}</div>
                      {item.hint && (
                        <div className="truncate text-[11px] text-[var(--muted-foreground)]">
                          {item.hint}
                        </div>
                      )}
                    </div>
                  </div>
                  {item.shortcut && (
                    <span className="shrink-0 font-mono text-[11px] text-[var(--muted-foreground)]">
                      {item.shortcut}
                    </span>
                  )}
                </button>
              )
            })
          )}
        </div>
      </div>
    </div>
  )
}

export function CommandPalette({ open, ...dialogProps }: CommandPaletteProps) {
  if (!open) return null
  return <CommandPaletteDialog {...dialogProps} />
}
