import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { BatchRenamePanel } from '@/features/rename/BatchRenamePanel'
import type { BatchRenamePreviewReport } from '@/types/ops'

const mocks = vi.hoisted(() => ({
  pickLocalDirectory: vi.fn(),
  previewBatchRename: vi.fn(),
  executeBatchRename: vi.fn(),
  undoBatchRename: vi.fn(),
  getLastRenameJournal: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  pickLocalDirectory: (...args: unknown[]) => mocks.pickLocalDirectory(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  previewBatchRename: (...args: unknown[]) => mocks.previewBatchRename(...args),
  executeBatchRename: (...args: unknown[]) => mocks.executeBatchRename(...args),
  undoBatchRename: (...args: unknown[]) => mocks.undoBatchRename(...args),
  getLastRenameJournal: (...args: unknown[]) => mocks.getLastRenameJournal(...args),
}))

function previewFixture(
  overrides: Partial<BatchRenamePreviewReport> = {},
): BatchRenamePreviewReport {
  return {
    directory: '/mock/dir',
    totalFiles: 2,
    changedFiles: 1,
    conflictCount: 0,
    items: [
      {
        oldPath: '/mock/dir/orders.csv',
        newPath: '/mock/dir/orders-clean.csv',
        oldName: 'orders.csv',
        newName: 'orders-clean.csv',
        changed: true,
        conflict: null,
      },
      {
        oldPath: '/mock/dir/report.txt',
        newPath: '/mock/dir/report.txt',
        oldName: 'report.txt',
        newName: 'report.txt',
        changed: false,
        conflict: null,
      },
    ],
    ...overrides,
  }
}

describe('BatchRenamePanel (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('loads last journal, previews dropped directory, executes rename and undoes safely', async () => {
    const journal = [{ fromPath: '/mock/dir/orders.csv', toPath: '/mock/dir/orders-clean.csv' }]
    mocks.getLastRenameJournal.mockResolvedValue(journal)
    mocks.previewBatchRename.mockResolvedValue(previewFixture())
    mocks.executeBatchRename.mockResolvedValue({
      renamedCount: 1,
      skippedCount: 1,
      journal,
    })
    mocks.undoBatchRename.mockResolvedValue({ renamedCount: 1, skippedCount: 0, journal: [] })
    const onNotify = vi.fn()
    render(<BatchRenamePanel droppedDir="/mock/dir" onNotify={onNotify} />)

    await waitFor(() => expect(mocks.previewBatchRename).toHaveBeenCalledTimes(1))
    expect(mocks.previewBatchRename).toHaveBeenCalledWith('/mock/dir', {
      extensions: [],
      recursive: false,
      find: '',
      replace: '',
      useRegex: false,
      template: '',
      prefix: '',
      suffix: '',
      caseMode: 'KEEP',
      seqStart: 1,
      dateLabel: '',
    })
    expect(await screen.findByText('orders-clean.csv')).toBeInTheDocument()
    expect(screen.getByText('将变更 1 个')).toBeInTheDocument()
    expect(screen.getByText('待重命名')).toBeInTheDocument()
    expect(screen.getByText('未变化')).toBeInTheDocument()
    const undoButton = await screen.findByRole('button', { name: /撤销上次（1）/ })

    fireEvent.click(screen.getByRole('button', { name: /执行重命名（1）/ }))
    await waitFor(() => expect(mocks.executeBatchRename).toHaveBeenCalledTimes(1))
    expect(mocks.executeBatchRename).toHaveBeenCalledWith('/mock/dir', expect.any(Object))
    await waitFor(() =>
      expect(onNotify).toHaveBeenCalledWith(
        'info',
        '批量重命名完成：成功 1 个，未变更跳过 1 个（支持一键撤销）',
      ),
    )
    await waitFor(() => expect(mocks.previewBatchRename).toHaveBeenCalledTimes(2))

    fireEvent.click(undoButton)
    await waitFor(() => expect(mocks.undoBatchRename).toHaveBeenCalledWith(journal))
    expect(onNotify).toHaveBeenCalledWith('info', '已安全回滚 1 个文件名')
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: /撤销上次/ })).not.toBeInTheDocument(),
    )
    await waitFor(() => expect(mocks.previewBatchRename).toHaveBeenCalledTimes(3))
  })

  it('blocks execution when preview contains conflicts', async () => {
    mocks.getLastRenameJournal.mockResolvedValue([])
    mocks.previewBatchRename.mockResolvedValue(
      previewFixture({
        conflictCount: 1,
        items: [
          {
            oldPath: '/mock/dir/a.csv',
            newPath: '/mock/dir/dup.csv',
            oldName: 'a.csv',
            newName: 'dup.csv',
            changed: true,
            conflict: '批内存在多个文件映射到相同目标文件名',
          },
        ],
        totalFiles: 1,
        changedFiles: 1,
      }),
    )
    const onNotify = vi.fn()
    render(<BatchRenamePanel droppedDir="/mock/dir" onNotify={onNotify} />)

    expect(await screen.findByText('冲突 1 个（已禁止执行）')).toBeInTheDocument()
    expect(screen.getByText('批内存在多个文件映射到相同目标文件名')).toBeInTheDocument()
    const executeButton = screen.getByRole('button', { name: /执行重命名（1）/ })
    expect(executeButton).toBeDisabled()
    fireEvent.click(executeButton)
    expect(mocks.executeBatchRename).not.toHaveBeenCalled()
  })

  it('chooses a directory and debounces rule changes including template tokens', async () => {
    mocks.getLastRenameJournal.mockRejectedValue(new Error('no tauri'))
    mocks.pickLocalDirectory.mockResolvedValue('/mock/dir2')
    mocks.previewBatchRename.mockResolvedValue(previewFixture({ directory: '/mock/dir2' }))
    const onNotify = vi.fn()
    render(<BatchRenamePanel onNotify={onNotify} />)

    expect(screen.getByText('尚未选择目录')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /选择目录/ }))
    await waitFor(() => expect(mocks.previewBatchRename).toHaveBeenCalledTimes(1))
    expect(mocks.previewBatchRename.mock.calls[0][0]).toBe('/mock/dir2')

    fireEvent.click(screen.getByRole('button', { name: '{date}' }))
    expect(screen.getByLabelText(/整名模板/)).toHaveValue('{date}')
    await waitFor(
      () => {
        expect(mocks.previewBatchRename.mock.calls.at(-1)?.[1]).toMatchObject({
          template: '{date}',
        })
      },
      { timeout: 1500 },
    )

    fireEvent.change(screen.getByPlaceholderText('默认今日 YYYYMMDD'), {
      target: { value: '20261229' },
    })
    fireEvent.click(screen.getByRole('button', { name: '{seq:03}' }))
    fireEvent.change(screen.getByLabelText('起始序号'), { target: { value: '5' } })
    fireEvent.change(screen.getByLabelText('大小写'), { target: { value: 'UPPER' } })
    await waitFor(
      () => {
        const lastCall = mocks.previewBatchRename.mock.calls.at(-1)
        expect(lastCall?.[1]).toEqual({
          extensions: [],
          recursive: false,
          find: '',
          replace: '',
          useRegex: false,
          template: '{date}{seq:03}',
          prefix: '',
          suffix: '',
          caseMode: 'UPPER',
          seqStart: 5,
          dateLabel: '20261229',
        })
      },
      { timeout: 1500 },
    )
  })

  it('invalidates preview immediately on rule edits or preview failure and refuses executing unpreviewed rules', async () => {
    mocks.getLastRenameJournal.mockResolvedValue([])
    mocks.previewBatchRename
      .mockResolvedValueOnce(previewFixture())
      .mockRejectedValueOnce(new Error('非法正则'))

    const onNotify = vi.fn()
    render(<BatchRenamePanel droppedDir="/mock/dir" onNotify={onNotify} />)
    await waitFor(() => expect(screen.getByText('orders-clean.csv')).toBeInTheDocument())

    const executeBtn = screen.getByRole('button', { name: /执行重命名/ })
    expect(executeBtn).toBeEnabled()

    // 修改规则后（260ms 防抖窗口内）预览必须立即失效，执行按钮立即禁用，杜绝执行未经预览的新模板
    fireEvent.change(screen.getByLabelText(/整名模板/), { target: { value: 'new_{seq}' } })
    expect(screen.queryByText('orders-clean.csv')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /执行重命名/ })).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: /执行重命名/ }))
    expect(mocks.executeBatchRename).not.toHaveBeenCalled()

    // 防抖触发的新预览报错后，旧预览也不能复活，按钮继续保持禁用
    await waitFor(() => expect(onNotify).toHaveBeenCalledWith('error', 'Error: 非法正则'), {
      timeout: 1500,
    })
    expect(screen.queryByText('orders-clean.csv')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /执行重命名/ })).toBeDisabled()
  })

  it('does not resurrect stale rename preview after rule A -> B -> A round-trip before debounce fires', async () => {
    mocks.getLastRenameJournal.mockResolvedValue([])
    mocks.previewBatchRename.mockResolvedValueOnce(previewFixture())

    render(<BatchRenamePanel droppedDir="/mock/dir" onNotify={vi.fn()} />)
    await waitFor(() => expect(screen.getByText('orders-clean.csv')).toBeInTheDocument())

    const templateInput = screen.getByLabelText(/整名模板/)
    fireEvent.change(templateInput, { target: { value: 'tmp_{seq}' } })
    expect(screen.queryByText('orders-clean.csv')).not.toBeInTheDocument()

    // 改回原值：旧预览已作废，在重新预览返回前不得复活或允许直接执行
    fireEvent.change(templateInput, { target: { value: '' } })
    expect(screen.queryByText('orders-clean.csv')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /执行重命名/ })).toBeDisabled()
  })
})
