import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/app/App'
import { resetRightDrawerStateForTest } from '@/hooks/useRightDrawer'
import { useTaskQueueStore } from '@/stores/taskQueue'
import type { DeepLinkPayload } from '@/types/platform'
import type { FileSniffResult } from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  drop: null as {
    onDrop: (paths: string[]) => void
    onHover: (hovering: boolean) => void
  } | null,
  menuHandlers: null as Record<string, () => void> | null,
  deepLinkHandler: null as ((payload: DeepLinkPayload) => void) | null,
  unlistenDrop: vi.fn(),
  unlistenMenu: vi.fn(),
  unlistenDeepLink: vi.fn(),
  pickLocalFile: vi.fn(),
  sniffFile: vi.fn(),
}))

const deepLinkPayload: DeepLinkPayload = {
  action: 'upload',
  server: 'https://platform.example.test',
  channelCode: 'ch-1',
  fileId: 99,
  templateCode: 'tpl-1',
}

function sniffFixture(path: string): FileSniffResult {
  const fileName = path.split(/[\\/]/).filter(Boolean).pop() || path
  return {
    fileName,
    byteSize: 1024,
    isChkFile: false,
    pairedChkPath: `${path}.chk`,
    pairedDataPath: null,
    hasUtf8Bom: false,
    lineEnding: 'LF',
    suggestedDelimiter: ',',
    suggestedFixedByteWidth: null,
    estimatedColumns: 3,
    sampleLines: 2,
  }
}

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/ipc')>()
  return {
    ...actual,
    listenFileDrop: (onDrop: (paths: string[]) => void, onHover: (hovering: boolean) => void) => {
      mocks.drop = { onDrop, onHover }
      return Promise.resolve(mocks.unlistenDrop)
    },
    pickLocalFile: (...args: unknown[]) => mocks.pickLocalFile(...args),
    sniffFile: (...args: unknown[]) => mocks.sniffFile(...args),
  }
})

vi.mock('@/lib/ipcOps', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/ipcOps')>()
  return {
    ...actual,
    listenMenuAction: (handlers: Record<string, () => void>) => {
      mocks.menuHandlers = handlers
      return Promise.resolve(mocks.unlistenMenu)
    },
    listenDeepLink: (handler: (payload: DeepLinkPayload) => void) => {
      mocks.deepLinkHandler = handler
      return Promise.resolve(mocks.unlistenDeepLink)
    },
  }
})

describe('App desktop events integration (React)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.style.colorScheme = ''
    resetRightDrawerStateForTest()
    useTaskQueueStore.getState().reset()
    mocks.drop = null
    mocks.menuHandlers = null
    mocks.deepLinkHandler = null
    mocks.unlistenDrop.mockReset()
    mocks.unlistenMenu.mockReset()
    mocks.unlistenDeepLink.mockReset()
    mocks.pickLocalFile.mockReset().mockResolvedValue('/mock/picked.csv')
    mocks.sniffFile.mockReset().mockImplementation(async (path: string) => sniffFixture(path))
  })

  it('wires drag hover/drop, menu actions, deep links and cleans up on unmount', async () => {
    const { unmount } = render(<App />)
    await waitFor(() =>
      expect(mocks.drop && mocks.menuHandlers && mocks.deepLinkHandler).toBeTruthy(),
    )

    // 拖入悬停浮层
    act(() => {
      mocks.drop?.onHover(true)
    })
    expect(screen.getByText('松手打开文件')).toBeInTheDocument()
    act(() => {
      mocks.drop?.onHover(false)
    })
    expect(screen.queryByText('松手打开文件')).not.toBeInTheDocument()

    // 拖入文件 → 嗅探 → 更新文件槽与最近文件
    act(() => {
      mocks.drop?.onDrop(['/mock/dropped.csv'])
    })
    await waitFor(() =>
      expect(window.localStorage.getItem('ottok.recentFiles')).toContain('/mock/dropped.csv'),
    )
    expect(screen.getByRole('heading', { level: 1 })).toBeInTheDocument()
    expect(document.body.textContent).toContain('dropped.csv')

    // 原生菜单与快捷键共享同一组命令
    act(() => {
      mocks.menuHandlers?.['open-settings']()
    })
    expect(screen.getByRole('button', { name: '关闭设置' })).toBeInTheDocument()
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.queryByRole('button', { name: '关闭设置' })).not.toBeInTheDocument()

    act(() => {
      mocks.menuHandlers?.['open-tips']()
    })
    expect(screen.getByText('快捷键与命令')).toBeInTheDocument()
    fireEvent.keyDown(window, { key: 'Escape' })

    act(() => {
      mocks.menuHandlers?.['command-palette']()
    })
    expect(screen.getByPlaceholderText(/搜索功能/)).toBeInTheDocument()
    fireEvent.keyDown(screen.getByPlaceholderText(/搜索功能/), { key: 'Escape' })
    expect(screen.queryByPlaceholderText(/搜索功能/)).not.toBeInTheDocument()

    const beforeTheme = document.documentElement.classList.contains('dark')
    act(() => {
      mocks.menuHandlers?.['toggle-theme']()
    })
    expect(document.documentElement.classList.contains('dark')).toBe(!beforeTheme)

    act(() => {
      mocks.menuHandlers?.['toggle-sidebar']()
    })
    expect(screen.getByRole('button', { name: '展开侧栏' })).toBeInTheDocument()
    act(() => {
      mocks.menuHandlers?.['toggle-sidebar']()
    })
    expect(screen.getByRole('button', { name: '收起侧栏' })).toBeInTheDocument()

    act(() => {
      void mocks.menuHandlers?.['open-file']()
    })
    await waitFor(() => expect(mocks.pickLocalFile).toHaveBeenCalledTimes(1))
    await waitFor(() =>
      expect(window.localStorage.getItem('ottok.recentFiles')).toContain('/mock/picked.csv'),
    )

    // 平台深链直接打开平台联动弹窗并带入服务器地址
    act(() => {
      mocks.deepLinkHandler?.(deepLinkPayload)
    })
    expect(screen.getByRole('button', { name: '关闭平台联动窗口' })).toBeInTheDocument()
    expect(screen.getByDisplayValue('https://platform.example.test')).toBeInTheDocument()

    unmount()
    expect(mocks.unlistenDrop).toHaveBeenCalledTimes(1)
    expect(mocks.unlistenMenu).toHaveBeenCalledTimes(1)
    expect(mocks.unlistenDeepLink).toHaveBeenCalledTimes(1)
  })

  it('discards a late sniff result when files are switched quickly A -> B', async () => {
    const { unmount } = render(<App />)
    await waitFor(() => expect(mocks.drop).toBeTruthy())

    let resolveA: ((value: FileSniffResult) => void) | null = null
    let resolveB: ((value: FileSniffResult) => void) | null = null
    mocks.sniffFile
      .mockImplementationOnce(
        () =>
          new Promise<FileSniffResult>((resolve) => {
            resolveA = resolve
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise<FileSniffResult>((resolve) => {
            resolveB = resolve
          }),
      )

    act(() => {
      mocks.drop?.onDrop(['/mock/a.csv'])
    })
    act(() => {
      mocks.drop?.onDrop(['/mock/b.csv'])
    })

    await act(async () => {
      resolveB?.(sniffFixture('/mock/b.csv'))
      await Promise.resolve()
    })
    expect(document.body.textContent).toContain('b.csv')

    await act(async () => {
      resolveA?.(sniffFixture('/mock/a.csv'))
      await Promise.resolve()
    })
    expect(document.body.textContent).toContain('b.csv')
    expect(document.body.textContent).not.toContain('a.csv')
    expect(JSON.parse(window.localStorage.getItem('ottok.recentFiles') ?? '[]')).toEqual([
      '/mock/b.csv',
    ])

    unmount()
  })
})
