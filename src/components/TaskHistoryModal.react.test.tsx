import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { TaskHistoryModal } from '@/components/TaskHistoryModal'
import type { TaskHistoryRecord } from '@/types/toolkit'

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

const records: TaskHistoryRecord[] = [
  {
    id: 't-2',
    timestampMs: 1767000000000,
    module: 'inspect',
    label: '正在流式预检…',
    status: 'error',
    inputPath: '/data/orders.csv',
    outputPath: '/data/out/report.csv',
    durationMs: 1200,
    summary: '发现异常行',
  },
  {
    id: 't-1',
    timestampMs: 1766990000000,
    module: 'maskMock',
    label: '脱敏完成',
    status: 'success',
    inputPath: null,
    outputPath: null,
    durationMs: 800,
    summary: '已完成',
  },
]

describe('TaskHistoryModal (React)', () => {
  beforeEach(() => {
    mocks.listTaskHistory.mockReset().mockResolvedValue(records)
    mocks.clearTaskHistory.mockReset().mockResolvedValue(undefined)
    mocks.openLocalDataDir.mockReset().mockResolvedValue(undefined)
  })

  it('loads history records and exposes open/reveal/close actions', async () => {
    const onClose = vi.fn()
    const onOpenFile = vi.fn()
    const onRevealPath = vi.fn()
    render(
      <TaskHistoryModal
        open
        onClose={onClose}
        onOpenFile={onOpenFile}
        onRevealPath={onRevealPath}
        onNotify={vi.fn()}
      />,
    )

    expect(screen.getByText('正在读取本地历史记录…')).toBeInTheDocument()
    expect(await screen.findByText('流式预检')).toBeInTheDocument()
    expect(screen.getByText('脱敏完成')).toBeInTheDocument()
    expect(screen.getByText(/1200ms/)).toBeInTheDocument()

    const openButtons = screen.getAllByRole('button', { name: /重开/ })
    fireEvent.click(openButtons[0])
    expect(onOpenFile).toHaveBeenCalledWith('/data/orders.csv', 'inspect')
    expect(onClose).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: /输出位置/ }))
    expect(onRevealPath).toHaveBeenCalledWith('/data/out/report.csv')

    fireEvent.click(screen.getByRole('button', { name: /打开目录/ }))
    await waitFor(() => expect(mocks.openLocalDataDir).toHaveBeenCalled())
  })

  it('clears history and reports empty state afterwards', async () => {
    const onNotify = vi.fn()
    render(
      <TaskHistoryModal
        open
        onClose={vi.fn()}
        onOpenFile={vi.fn()}
        onRevealPath={vi.fn()}
        onNotify={onNotify}
      />,
    )
    await screen.findByText('流式预检')

    fireEvent.click(screen.getByRole('button', { name: /清空/ }))
    await waitFor(() => expect(mocks.clearTaskHistory).toHaveBeenCalled())
    expect(await screen.findByText('暂无执行记录')).toBeInTheDocument()
    expect(onNotify).toHaveBeenCalledWith('info', '已清空本地任务历史')
  })

  it('renders empty state and handles load failure notification', async () => {
    mocks.listTaskHistory.mockRejectedValueOnce(new Error('读取失败'))
    const onNotify = vi.fn()
    render(
      <TaskHistoryModal
        open
        onClose={vi.fn()}
        onOpenFile={vi.fn()}
        onRevealPath={vi.fn()}
        onNotify={onNotify}
      />,
    )
    expect(await screen.findByText('暂无执行记录')).toBeInTheDocument()
    expect(onNotify).toHaveBeenCalledWith('error', 'Error: 读取失败')
  })
})
