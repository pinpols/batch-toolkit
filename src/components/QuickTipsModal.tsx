import { useEffect, useRef, useState } from 'react'
import { Check, Copy, HelpCircle, Terminal, X } from 'lucide-react'

import { UiButton } from '@/components/ui/UiButton'

export interface QuickTipsModalProps {
  open: boolean
  onClose: () => void
}

interface CopyCommandItem {
  id: string
  label: string
  hint?: string
  command: string
  platform?: 'macos' | 'windows'
}

const ALL_COMMANDS: CopyCommandItem[] = [
  {
    id: 'mac-xattr',
    label: '解除 macOS 应用隔离',
    platform: 'macos',
    command: 'xattr -cr /Applications/OttoK.app',
  },
  {
    id: 'win-install',
    label: 'Windows 安装脚本',
    hint: '自动选择安装盘符',
    platform: 'windows',
    command:
      '$dir = if (Test-Path "D:\\") { "D:\\OttoK" } else { "C:\\OttoK" }; Start-Process .\\OttoK_*_x64-setup.exe -ArgumentList "/S /D=$dir" -Wait',
  },
  {
    id: 'cli-inspect',
    label: '大文件体检',
    command: 'ottok inspect ./orders.csv --delimiter ,',
  },
  {
    id: 'cli-chk',
    label: '生成与校验 .chk',
    command: 'ottok chk-gen ./orders.csv && ottok chk-verify ./orders.csv',
  },
  {
    id: 'cli-log',
    label: '日志分析与切片',
    command:
      'ottok log-analyze ./app.log && ottok log-slice ./app.log -o ./slice.log --start "2026-12-26 02:10:00" --end "2026-12-26 02:15:00"',
  },
]

const SHORTCUTS = [
  { key: '⌘K', label: '命令面板' },
  { key: '⌘O', label: '打开文件' },
  { key: '⌘1–9', label: '切换模块' },
  { key: '⌘,', label: '偏好设置' },
  { key: '⌘\\', label: '切换侧边栏' },
  { key: '⌘⇧D', label: '切换主题' },
]

function QuickTipsDialog({ onClose }: { onClose: () => void }) {
  const [copiedId, setCopiedId] = useState<string | null>(null)
  const isWindowsDefault =
    typeof navigator !== 'undefined' && navigator.userAgent.toLowerCase().includes('windows')
  const [platformTab, setPlatformTab] = useState<'macos' | 'windows'>(
    isWindowsDefault ? 'windows' : 'macos',
  )
  const copyTimerRef = useRef<number | null>(null)

  useEffect(
    () => () => {
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
    },
    [],
  )

  const visibleCommands = ALL_COMMANDS.filter(
    (item) => !item.platform || item.platform === platformTab,
  )

  async function copyCmd(item: CopyCommandItem) {
    try {
      await navigator.clipboard.writeText(item.command)
      setCopiedId(item.id)
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
      copyTimerRef.current = window.setTimeout(() => {
        setCopiedId(null)
        copyTimerRef.current = null
      }, 1500)
    } catch {
      // 剪贴板不可用时静默忽略
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4 backdrop-blur-[2px]"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div className="flex max-h-[85vh] w-full max-w-lg flex-col overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--card)] shadow-2xl">
        <div className="flex items-center justify-between border-b border-[var(--border)]/70 px-4 py-3">
          <div className="flex items-center gap-2 text-[13px] font-semibold text-[var(--foreground)]">
            <HelpCircle className="h-4 w-4 text-[var(--primary)]" />
            <span>快捷键与命令</span>
          </div>
          <button
            type="button"
            className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--foreground)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
            aria-label="关闭速查"
            onClick={onClose}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex flex-col gap-4 overflow-y-auto p-4">
          <div>
            <div className="mb-2 text-[11px] font-semibold text-[var(--muted-foreground)]">
              快捷键
            </div>
            <div className="grid grid-cols-2 gap-2">
              {SHORTCUTS.map((s) => (
                <div
                  key={s.key}
                  className="ot-tile flex items-center justify-between gap-2 !py-1.5 text-xs"
                >
                  <span className="text-[var(--foreground)]/85">{s.label}</span>
                  <kbd className="rounded border border-[var(--border)] bg-[var(--muted)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--muted-foreground)]">
                    {s.key}
                  </kbd>
                </div>
              ))}
            </div>
          </div>

          <div>
            <div className="mb-2 flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-[11px] font-semibold text-[var(--muted-foreground)]">
                <Terminal className="h-3.5 w-3.5" />
                <span>常用命令</span>
              </div>
              <div className="inline-flex items-center gap-0.5 rounded-md bg-[var(--muted)] p-0.5">
                {(
                  [
                    { id: 'macos', label: 'macOS' },
                    { id: 'windows', label: 'Windows' },
                  ] as const
                ).map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    className={`cursor-pointer rounded px-2 py-0.5 text-[11px] transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                      platformTab === p.id
                        ? 'bg-[var(--card)] font-medium text-[var(--foreground)] shadow-xs'
                        : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]'
                    }`}
                    onClick={() => setPlatformTab(p.id)}
                  >
                    {p.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex flex-col gap-2">
              {visibleCommands.map((item) => (
                <div
                  key={item.id}
                  className="ot-tile flex items-center justify-between gap-3 !py-2"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5 text-[11px] text-[var(--muted-foreground)]">
                      <span className="font-medium text-[var(--foreground)]/85">{item.label}</span>
                      {item.hint && <span className="opacity-80">· {item.hint}</span>}
                    </div>
                    <code className="mt-1 block overflow-x-auto whitespace-nowrap pb-0.5 font-mono text-[11px] text-[var(--foreground)]">
                      {item.command}
                    </code>
                  </div>
                  <UiButton
                    size="sm"
                    className="shrink-0 whitespace-nowrap"
                    onClick={() => void copyCmd(item)}
                  >
                    {copiedId === item.id ? (
                      <Check className="h-3.5 w-3.5 text-[var(--success)]" />
                    ) : (
                      <Copy className="h-3.5 w-3.5" />
                    )}
                    {copiedId === item.id ? '已复制' : '复制'}
                  </UiButton>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  )
}

export function QuickTipsModal({ open, onClose }: QuickTipsModalProps) {
  if (!open) return null
  return <QuickTipsDialog onClose={onClose} />
}
