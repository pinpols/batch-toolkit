import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { WorkbenchRightDrawer } from '@/components/layout/WorkbenchRightDrawer'
import {
  DEFAULT_DRAWER_WIDTH,
  MIN_DRAWER_WIDTH,
  getRightDrawerState,
  openDrawer,
  resetRightDrawerStateForTest,
} from '@/hooks/useRightDrawer'
import type { RunningTask } from '@/stores/taskQueue'
import type { TaskHistoryRecord, WorkbenchModule } from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  listTaskHistory: vi.fn(),
  clearTaskHistory: vi.fn(),
  openLocalDataDir: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  listTaskHistory: (...args: unknown[]) => mocks.listTaskHistory(...args),
  clearTaskHistory: (...args: unknown[]) => mocks.clearTaskHistory(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  openLocalDataDir: (...args: unknown[]) => mocks.openLocalDataDir(...args),
}))

const moduleTitles: Record<WorkbenchModule, string> = {
  inspect: '文件预检',
  sidecar: '清单验签',
  explore: '浏览检索',
  transform: '清洗转码',
  reconcile: '离线对账',
  maskMock: '脱敏造数',
  recipe: '流程编排',
  logOps: '大日志分析',
  rename: '批量重命名',
}

const historyRecord: TaskHistoryRecord = {
  id: 't-history',
  timestampMs: 1767000000000,
  module: 'inspect',
  label: '正在流式预检…',
  status: 'success',
  inputPath: '/data/orders.csv',
  outputPath: '/data/out/orders.csv',
  durationMs: 1500,
  summary: '预检完成',
}

describe('WorkbenchRightDrawer (React)', () => {
  const originalRect = HTMLElement.prototype.getBoundingClientRect

  beforeEach(() => {
    window.localStorage.clear()
    resetRightDrawerStateForTest()
    mocks.listTaskHistory.mockReset().mockResolvedValue([historyRecord])
    mocks.clearTaskHistory.mockReset().mockResolvedValue(undefined)
    mocks.openLocalDataDir.mockReset().mockResolvedValue('/mock/.ottok')
    HTMLElement.prototype.getBoundingClientRect = function getBoundingClientRect() {
      const width = this.tagName === 'MAIN' ? 1200 : 300
      return {
        width,
        height: 800,
        top: 0,
        left: 0,
        right: width,
        bottom: 800,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      } as DOMRect
    }
  })

  afterEach(() => {
    HTMLElement.prototype.getBoundingClientRect = originalRect
  })

  function renderDrawer(
    overrides: Partial<React.ComponentProps<typeof WorkbenchRightDrawer>> = {},
  ) {
    const props: React.ComponentProps<typeof WorkbenchRightDrawer> = {
      sidebarOpen: true,
      runningTasks: [],
      moduleTitles,
      historyVersion: 0,
      onOpenFile: vi.fn(),
      onRevealPath: vi.fn(),
      onJumpModule: vi.fn(),
      onCancelTask: vi.fn(),
      onNotify: vi.fn(),
      ...overrides,
    }
    const utils = render(
      <main>
        <WorkbenchRightDrawer {...props} />
      </main>,
    )
    return { props, ...utils }
  }

  it('drags to resize with min/max clamping, resets on double click and toggles expansion', () => {
    act(() => {
      openDrawer()
    })
    renderDrawer()
    const separator = screen.getByRole('separator', { name: '调整右侧栏宽度' })
    expect(getRightDrawerState().width).toBe(DEFAULT_DRAWER_WIDTH)

    fireEvent.pointerDown(separator, { clientX: 500 })
    expect(getRightDrawerState().resizing).toBe(true)
    expect(document.body.style.cursor).toBe('col-resize')

    // 向右拖到极小值，被 MIN_DRAWER_WIDTH 夹紧
    fireEvent.pointerMove(window, { clientX: 700 })
    expect(getRightDrawerState().width).toBe(MIN_DRAWER_WIDTH)
    expect(window.localStorage.getItem('ottok.rightDrawer.width')).toBe(String(MIN_DRAWER_WIDTH))

    // 向左拖到超大值，被主工作区最小宽度约束（1200 - 580 = 620）
    fireEvent.pointerMove(window, { clientX: 150 })
    expect(getRightDrawerState().width).toBe(620)
    fireEvent.pointerUp(window)
    expect(getRightDrawerState().resizing).toBe(false)
    expect(document.body.style.cursor).toBe('')

    fireEvent.doubleClick(separator)
    expect(getRightDrawerState().width).toBe(DEFAULT_DRAWER_WIDTH)

    fireEvent.click(screen.getByRole('button', { name: '展开全宽' }))
    expect(getRightDrawerState().expanded).toBe(true)
    expect(screen.queryByRole('separator', { name: '调整右侧栏宽度' })).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '还原分栏' }))
    expect(getRightDrawerState().expanded).toBe(false)
    expect(screen.getByRole('separator', { name: '调整右侧栏宽度' })).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '收起右侧栏' }))
    expect(getRightDrawerState().open).toBe(false)
  })

  it('shows running tasks, loads history, and wires cancel/open/reveal/clear actions', async () => {
    act(() => {
      openDrawer()
    })
    const runningTasks: RunningTask[] = [
      {
        id: 'task-a',
        module: 'inspect',
        label: '正在预检',
        inputPath: '/tmp/orders.csv',
        startedAt: Date.now(),
        progress: {
          bytesProcessed: 500,
          totalBytes: 1000,
          linesProcessed: 50,
          throughputMbS: 10,
          done: false,
        },
      },
    ]
    const { props } = renderDrawer({ runningTasks })

    expect(screen.getByText(/运行中（1）/)).toBeInTheDocument()
    expect(screen.getByText(/文件预检 · 正在预检/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '取消' }))
    expect(props.onCancelTask).toHaveBeenCalledWith('task-a')

    fireEvent.click(screen.getByRole('button', { name: /文件预检 · 正在预检/ }))
    expect(props.onJumpModule).toHaveBeenCalledWith('inspect')

    expect(await screen.findByText('流式预检')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '重开' }))
    expect(props.onOpenFile).toHaveBeenCalledWith('/data/orders.csv', 'inspect')

    fireEvent.click(screen.getByRole('button', { name: '定位' }))
    expect(props.onRevealPath).toHaveBeenCalledWith('/data/out/orders.csv')

    fireEvent.click(screen.getByRole('button', { name: /清空/ }))
    await waitFor(() => expect(mocks.clearTaskHistory).toHaveBeenCalled())
    expect(await screen.findByText('暂无任务记录')).toBeInTheDocument()
    expect(props.onNotify).toHaveBeenCalledWith('info', '已清空本地任务历史')

    fireEvent.click(screen.getByRole('button', { name: /目录/ }))
    await waitFor(() => expect(mocks.openLocalDataDir).toHaveBeenCalled())
  })

  it('reloads activity history when historyVersion changes while open', async () => {
    act(() => {
      openDrawer()
    })
    const { rerender, props } = renderDrawer()
    await screen.findByText('流式预检')
    expect(mocks.listTaskHistory).toHaveBeenCalledTimes(1)

    mocks.listTaskHistory.mockResolvedValueOnce([
      { ...historyRecord, id: 't-new', label: '最新任务', status: 'error', summary: '失败' },
    ])
    rerender(
      <main>
        <WorkbenchRightDrawer {...props} historyVersion={1} />
      </main>,
    )
    expect(await screen.findByText('最新任务')).toBeInTheDocument()
    expect(mocks.listTaskHistory).toHaveBeenCalledTimes(2)
  })
})
