import { useState } from 'react'
import {
  ChevronRight,
  Cloud,
  FileSearch,
  FolderPen,
  GitCompareArrows,
  type LucideIcon,
  Moon,
  ScanSearch,
  Scissors,
  ScrollText,
  Settings,
  ShieldCheck,
  Sparkles,
  Sun,
  Workflow,
} from 'lucide-react'

import { useTheme } from '@/hooks/useTheme'
import type { WorkbenchModule } from '@/types/toolkit'

export interface WorkbenchSidebarProps {
  activeModule: WorkbenchModule
  runningModules?: Set<WorkbenchModule>
  platformConnected?: boolean
  platformUserLabel?: string
  onSelect: (module: WorkbenchModule) => void
  onOpenPlatform: () => void
  onOpenSettings: () => void
}

interface NavItem {
  id: WorkbenchModule
  label: string
  shortcut: string
  icon: LucideIcon
}

const navGroups: Array<{ title: string; items: NavItem[] }> = [
  {
    title: '巡检与契约',
    items: [
      { id: 'inspect', label: '文件预检', shortcut: '⌘1', icon: ScanSearch },
      { id: 'sidecar', label: '清单验签', shortcut: '⌘2', icon: ShieldCheck },
      { id: 'explore', label: '浏览检索', shortcut: '⌘3', icon: FileSearch },
    ],
  },
  {
    title: '加工与对账',
    items: [
      { id: 'transform', label: '清洗转码', shortcut: '⌘4', icon: Scissors },
      { id: 'reconcile', label: '离线对账', shortcut: '⌘5', icon: GitCompareArrows },
      { id: 'maskMock', label: '脱敏造数', shortcut: '⌘6', icon: Sparkles },
    ],
  },
  {
    title: '运维与批量',
    items: [
      { id: 'recipe', label: '流程编排', shortcut: '⌘7', icon: Workflow },
      { id: 'logOps', label: '大日志分析', shortcut: '⌘8', icon: ScrollText },
      { id: 'rename', label: '批量重命名', shortcut: '⌘9', icon: FolderPen },
    ],
  },
]

function groupHasRunning(items: NavItem[], running?: Set<WorkbenchModule>): boolean {
  return Boolean(running && items.some((item) => running.has(item.id)))
}

export function WorkbenchSidebar({
  activeModule,
  runningModules,
  platformConnected = false,
  platformUserLabel = '',
  onSelect,
  onOpenPlatform,
  onOpenSettings,
}: WorkbenchSidebarProps) {
  const { isDark, setThemeMode } = useTheme()
  // 默认全部展开，会话内可按需折叠分组
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(new Set())

  function toggleGroup(title: string) {
    setCollapsedGroups((prev) => {
      const next = new Set(prev)
      if (next.has(title)) next.delete(title)
      else next.add(title)
      return next
    })
  }

  function toggleLightDark() {
    setThemeMode(isDark ? 'light' : 'dark')
  }

  return (
    <aside className="flex h-full w-52 shrink-0 select-none flex-col justify-between bg-[var(--shell)] pb-2.5">
      <div>
        {/* 侧栏顶部 48px 原生拖拽区（留给红绿灯与常驻折叠/前进/后退导航组） */}
        <div data-tauri-drag-region className="h-12 shrink-0" />

        {/* 品牌行（对齐 Codex 顶栏下方布局） */}
        <div className="mb-2 flex items-center gap-2 px-3.5">
          <img
            src="/icons/otter-toolkit-light.png"
            alt="OttoK"
            className="h-5 w-5 rounded-md dark:hidden"
          />
          <img
            src="/icons/otter-toolkit-dark.png"
            alt="OttoK"
            className="hidden h-5 w-5 rounded-md dark:block"
          />
          <span className="text-[17px] font-semibold tracking-tight text-[var(--foreground)]">
            OttoK
          </span>
        </div>

        <nav className="flex flex-col px-2.5" aria-label="功能模块导航">
          {navGroups.map((group, groupIdx) => {
            const collapsed = collapsedGroups.has(group.title)
            return (
              <div
                key={group.title}
                className={`flex flex-col ${
                  groupIdx > 0
                    ? collapsedGroups.has(navGroups[groupIdx - 1].title)
                      ? 'mt-1'
                      : 'mt-2.5'
                    : ''
                }`}
              >
                <button
                  type="button"
                  className="group flex h-8 w-full cursor-pointer items-center justify-between rounded-lg px-2 text-left text-[13px] font-medium text-[var(--foreground)]/72 transition hover:bg-[var(--muted)]/55 hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                  aria-expanded={!collapsed}
                  onClick={() => toggleGroup(group.title)}
                >
                  <span className="flex items-center gap-1.5">
                    <span>{group.title}</span>
                    {collapsed && groupHasRunning(group.items, runningModules) && (
                      <span
                        className="inline-flex h-1.5 w-1.5 rounded-full bg-[var(--primary)] motion-safe:animate-pulse"
                        title="该分组有后台任务运行中"
                      />
                    )}
                  </span>
                  <ChevronRight
                    className={`h-3.5 w-3.5 text-[var(--muted-foreground)]/60 transition-transform duration-180 ease-out group-hover:text-[var(--muted-foreground)] motion-reduce:transition-none ${
                      collapsed ? 'rotate-0' : 'rotate-90'
                    }`}
                    strokeWidth={1.6}
                  />
                </button>

                <div
                  className={`grid transition-[grid-template-rows,opacity] duration-180 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
                    collapsed ? 'grid-rows-[0fr] opacity-0' : 'mt-0.5 grid-rows-[1fr] opacity-100'
                  }`}
                >
                  <div className="overflow-hidden">
                    <div className="flex flex-col gap-0.5">
                      {group.items.map((item) => {
                        const Icon = item.icon
                        const active = activeModule === item.id
                        return (
                          <button
                            key={item.id}
                            type="button"
                            className={`group flex h-9 w-full cursor-pointer items-center gap-2.5 rounded-lg pl-3.5 pr-2 text-left text-sm transition duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                              active
                                ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-2xs dark:bg-[var(--muted)]'
                                : 'font-normal text-[var(--foreground)]/92 hover:bg-[var(--muted)]/60 hover:text-[var(--foreground)]'
                            }`}
                            title={`${item.label} (${item.shortcut})`}
                            onClick={() => onSelect(item.id)}
                          >
                            <Icon
                              className={`h-4 w-4 shrink-0 transition duration-150 ${
                                active
                                  ? 'text-[var(--primary)]'
                                  : 'text-[var(--foreground)]/72 group-hover:text-[var(--foreground)]'
                              }`}
                              strokeWidth={1.75}
                            />
                            <span className="flex-1 truncate">{item.label}</span>
                            {runningModules?.has(item.id) ? (
                              <span
                                className="inline-flex h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--primary)] motion-safe:animate-pulse"
                                title="后台任务运行中"
                              />
                            ) : (
                              <span className="font-mono text-[11px] text-[var(--muted-foreground)]/55 opacity-0 transition-opacity duration-150 group-hover:opacity-100">
                                {item.shortcut}
                              </span>
                            )}
                          </button>
                        )
                      })}
                    </div>
                  </div>
                </div>
              </div>
            )
          })}
        </nav>
      </div>

      {/* 底部工具条：左平台连接状态入口，右主题与设置图标 */}
      <div className="flex items-center justify-between px-3 pt-2 text-xs">
        <button
          type="button"
          className={`ot-tip inline-flex h-7 min-w-0 cursor-pointer items-center gap-1.5 rounded-md px-1.5 text-[13px] transition duration-150 active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
            platformConnected
              ? 'text-[var(--success)] hover:bg-[var(--success)]/12'
              : 'text-[var(--muted-foreground)] hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)]'
          }`}
          data-tip={
            platformConnected ? `已连接 ${platformUserLabel || 'OtterFlow'}` : '连接 OtterFlow 平台'
          }
          data-tip-pos="top"
          data-tip-align="start"
          aria-label="OtterFlow 平台"
          onClick={onOpenPlatform}
        >
          <Cloud className="h-[14px] w-[14px] shrink-0" strokeWidth={1.5} />
          <span
            className={`max-w-[118px] truncate ${platformConnected ? 'font-mono text-xs' : ''}`}
          >
            {platformConnected ? platformUserLabel || 'OtterFlow' : '离线模式'}
          </span>
        </button>

        <div className="flex items-center gap-0.5">
          <button
            type="button"
            className="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition duration-150 hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            data-tip={isDark ? '切换明亮' : '切换暗黑'}
            data-tip-pos="top"
            data-tip-align="end"
            aria-label={isDark ? '切换为明亮模式' : '切换为暗黑模式'}
            onClick={toggleLightDark}
          >
            {isDark ? (
              <Sun className="h-[15px] w-[15px]" strokeWidth={1.5} />
            ) : (
              <Moon className="h-[15px] w-[15px]" strokeWidth={1.5} />
            )}
          </button>

          <button
            type="button"
            className="ot-tip inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition duration-150 hover:bg-[var(--muted)]/80 hover:text-[var(--foreground)] active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            data-tip="设置 ⌘,"
            data-tip-pos="top"
            data-tip-align="end"
            aria-label="设置"
            onClick={onOpenSettings}
          >
            <Settings className="h-[15px] w-[15px]" strokeWidth={1.5} />
          </button>
        </div>
      </div>
    </aside>
  )
}
