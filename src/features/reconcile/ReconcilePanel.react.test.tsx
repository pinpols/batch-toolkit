import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { ReconcilePanel, type ReconcilePanelProps } from '@/features/reconcile/ReconcilePanel'
import type { ReconcileReport } from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  reconcileFiles: vi.fn(),
  pickLocalFile: vi.fn(),
  pickSavePath: vi.fn(),
  writeTextFile: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  reconcileFiles: (...args: unknown[]) => mocks.reconcileFiles(...args),
  pickLocalFile: (...args: unknown[]) => mocks.pickLocalFile(...args),
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

function reportFixture(overrides: Partial<ReconcileReport> = {}): ReconcileReport {
  return {
    leftFile: '/tmp/a.csv',
    rightFile: '/tmp/b.csv',
    leftRecords: 2,
    rightRecords: 2,
    matchedCount: 1,
    leftOnlyCount: 0,
    rightOnlyCount: 0,
    mismatchCount: 1,
    duplicateLeftKeys: 1,
    duplicateRightKeys: 1,
    identical: false,
    keyLimitReached: false,
    elapsedMs: 2,
    exportedPath: null,
    diffs: [
      {
        kind: 'VALUE_MISMATCH',
        key: '1',
        leftLine: 2,
        rightLine: 3,
        detail: '同主键但字段内容不一致',
      },
    ],
    ...overrides,
  }
}

function renderPanel(overrides: Partial<ReconcilePanelProps> = {}) {
  const props: ReconcilePanelProps = {
    filePath: '/tmp/a.csv',
    delimiter: ',',
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
  const result = render(<ReconcilePanel {...props} />)
  return { ...result, props }
}

describe('ReconcilePanel (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('renders duplicate key warning badge and mismatch rows after reconcile', async () => {
    mocks.reconcileFiles.mockResolvedValueOnce(reportFixture())
    const { props } = renderPanel()

    fireEvent.change(screen.getByPlaceholderText('选择或粘贴右侧文件路径'), {
      target: { value: '/tmp/b.csv' },
    })
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))

    await waitFor(() => expect(mocks.reconcileFiles).toHaveBeenCalledTimes(1))
    expect(screen.getByText('重复主键：左 1 / 右 1')).toBeInTheDocument()
    expect(screen.getAllByText('内容不一致').length).toBeGreaterThan(0)
    expect(screen.getByText('同主键但字段内容不一致')).toBeInTheDocument()

    expect(mocks.reconcileFiles.mock.calls[0][0]).toBe('reconcile-test')
    expect(mocks.reconcileFiles.mock.calls[0][1]).toBe('/tmp/a.csv')
    expect(mocks.reconcileFiles.mock.calls[0][2]).toBe('/tmp/b.csv')
    expect(mocks.reconcileFiles.mock.calls[0][3]).toEqual({
      delimiter: ',',
      csvQuoted: true,
      keyColumn: 0,
      keyColumns: [],
      ignoreColumns: [],
      amountColumn: null,
      amountTolerance: null,
      skipHeader: true,
      maxDiffs: 100,
      maxKeys: null,
      exportDiffPath: null,
    })
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'reconcile-test',
      '正在流式执行双文件离线对账…',
      '/tmp/a.csv',
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('reconcile-test', {
      status: 'error',
      summary: '发现差异：左多 0 / 右多 0 / 内容不符 1',
      outputPath: null,
    })
    expect(props.onNotify).toHaveBeenCalledWith('error', '发现差异：左多 0 / 右多 0 / 内容不符 1')

    // 导出对账诊断 Markdown 报告
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/a.reconcile_report.md')
    mocks.writeTextFile.mockResolvedValueOnce(undefined)
    fireEvent.click(screen.getByRole('button', { name: /导出报告/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('/tmp/a.reconcile_report.csv.md')
    const [target, content] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(target).toBe('/tmp/a.reconcile_report.md')
    expect(content).toContain('# OttoK 离线双文件对账报告')
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '已导出对账诊断报告：/tmp/a.reconcile_report.md',
    )
  })

  it('forwards multi-column keys, ignored columns, amount tolerance, header flag and diff export', async () => {
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/reconcile-diff.csv')
    mocks.reconcileFiles.mockResolvedValueOnce(
      reportFixture({
        identical: true,
        duplicateLeftKeys: 0,
        duplicateRightKeys: 0,
        matchedCount: 120000,
        mismatchCount: 0,
        diffs: [],
        elapsedMs: 1200,
        exportedPath: '/tmp/reconcile-diff.csv',
      }),
    )
    const { props } = renderPanel({ delimiter: '|' })

    fireEvent.change(screen.getByPlaceholderText('选择或粘贴右侧文件路径'), {
      target: { value: '/tmp/b.csv' },
    })
    fireEvent.change(screen.getByLabelText('匹配主键列（多列用逗号）'), {
      target: { value: '0,2' },
    })
    fireEvent.change(screen.getByLabelText('跳过不对比的列'), {
      target: { value: '5, 6' },
    })
    fireEvent.change(screen.getByLabelText('允许误差的金额列'), {
      target: { value: '3' },
    })
    fireEvent.change(screen.getByLabelText('最大允许误差'), {
      target: { value: '0.01' },
    })
    fireEvent.click(screen.getByLabelText('跳过首行表头'))
    fireEvent.click(screen.getByRole('button', { name: /导出差异/ }))

    await waitFor(() => expect(mocks.reconcileFiles).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('reconcile-diff.csv')
    expect(mocks.reconcileFiles.mock.calls[0][3]).toEqual({
      delimiter: '|',
      csvQuoted: true,
      keyColumn: null,
      keyColumns: [0, 2],
      ignoreColumns: [5, 6],
      amountColumn: 3,
      amountTolerance: '0.01',
      skipHeader: false,
      maxDiffs: 100,
      maxKeys: null,
      exportDiffPath: '/tmp/reconcile-diff.csv',
    })
    expect(props.onNotify).toHaveBeenCalledWith('info', '对账完全一致（120,000 条，耗时 1.20 s）')
    expect(screen.queryByText(/重复主键/)).not.toBeInTheDocument()
  })

  it('picks the right comparison file through the shared file picker', async () => {
    mocks.pickLocalFile.mockResolvedValueOnce('/tmp/picked.csv')
    renderPanel()
    fireEvent.click(screen.getByText('选择', { selector: 'button' }))
    await waitFor(() =>
      expect(screen.getByPlaceholderText('选择或粘贴右侧文件路径')).toHaveValue('/tmp/picked.csv'),
    )
  })

  it('invalidates previous reconcile report immediately when inputs change and drops stale late responses', async () => {
    let resolveStale!: (value: ReconcileReport) => void
    const stalePromise = new Promise<ReconcileReport>((resolve) => {
      resolveStale = resolve
    })
    mocks.reconcileFiles
      .mockResolvedValueOnce(reportFixture({ leftFile: '/tmp/a.csv', rightFile: '/tmp/b.csv' }))
      .mockReturnValueOnce(stalePromise)

    renderPanel({ filePath: '/tmp/a.csv' })
    const rightInput = screen.getByPlaceholderText('选择或粘贴右侧文件路径')
    fireEvent.change(rightInput, { target: { value: '/tmp/b.csv' } })
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))

    await waitFor(() =>
      expect(screen.getByRole('button', { name: /导出报告 \(\.md\)/ })).toBeInTheDocument(),
    )

    // 将右侧文件替换为 C：旧 A/B 报告与导出按钮必须立即失效消失
    fireEvent.change(rightInput, { target: { value: '/tmp/c.csv' } })
    expect(screen.queryByRole('button', { name: /导出报告 \(\.md\)/ })).not.toBeInTheDocument()
    expect(screen.queryByText('ORD-100')).not.toBeInTheDocument()

    // 发起 A vs C 对账，并在返回前再次修改右侧为 D：A vs C 的迟到结果必须被丢弃
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))
    await waitFor(() => expect(mocks.reconcileFiles).toHaveBeenCalledTimes(2))
    fireEvent.change(rightInput, { target: { value: '/tmp/d.csv' } })

    resolveStale(reportFixture({ leftFile: '/tmp/a.csv', rightFile: '/tmp/c.csv' }))
    await Promise.resolve()
    expect(screen.queryByRole('button', { name: /导出报告 \(\.md\)/ })).not.toBeInTheDocument()
  })

  it('aborts report export if inputs change while the save dialog is open', async () => {
    let resolveSave!: (value: string | null) => void
    const savePromise = new Promise<string | null>((resolve) => {
      resolveSave = resolve
    })
    mocks.reconcileFiles.mockResolvedValueOnce(
      reportFixture({ leftFile: '/tmp/a.csv', rightFile: '/tmp/b.csv' }),
    )
    mocks.pickSavePath.mockReturnValueOnce(savePromise)

    renderPanel({ filePath: '/tmp/a.csv' })
    const rightInput = screen.getByPlaceholderText('选择或粘贴右侧文件路径')
    fireEvent.change(rightInput, { target: { value: '/tmp/b.csv' } })
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /导出报告 \(\.md\)/ })).toBeInTheDocument(),
    )

    // 打开保存弹窗后立刻修改右侧对比文件，随后保存弹窗返回路径：不得写出已失效的旧报告
    fireEvent.click(screen.getByRole('button', { name: /导出报告 \(\.md\)/ }))
    fireEvent.change(rightInput, { target: { value: '/tmp/c.csv' } })
    resolveSave('/tmp/stale-report.md')
    await Promise.resolve()
    expect(mocks.writeTextFile).not.toHaveBeenCalled()
  })

  it('does not resurrect stale reconcile report or export it after B -> C -> B input round-trip', async () => {
    let resolveSave!: (value: string | null) => void
    const savePromise = new Promise<string | null>((resolve) => {
      resolveSave = resolve
    })
    mocks.reconcileFiles.mockResolvedValueOnce(
      reportFixture({ leftFile: '/tmp/a.csv', rightFile: '/tmp/b.csv' }),
    )
    mocks.pickSavePath.mockReturnValueOnce(savePromise)

    renderPanel({ filePath: '/tmp/a.csv' })
    const rightInput = screen.getByPlaceholderText('选择或粘贴右侧文件路径')
    fireEvent.change(rightInput, { target: { value: '/tmp/b.csv' } })
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /导出报告 \(\.md\)/ })).toBeInTheDocument(),
    )

    // P1-01 反例：打开保存弹窗 -> B 改 C -> C 改回 B -> 保存弹窗返回路径
    fireEvent.click(screen.getByRole('button', { name: /导出报告 \(\.md\)/ }))
    fireEvent.change(rightInput, { target: { value: '/tmp/c.csv' } })
    expect(screen.queryByRole('button', { name: /导出报告 \(\.md\)/ })).not.toBeInTheDocument()

    fireEvent.change(rightInput, { target: { value: '/tmp/b.csv' } })
    // 改回 B 后，已被清空作废的旧报告绝不能重新生效
    expect(screen.queryByRole('button', { name: /导出报告 \(\.md\)/ })).not.toBeInTheDocument()

    resolveSave('/tmp/roundtrip-stale.md')
    await Promise.resolve()
    await Promise.resolve()
    expect(mocks.writeTextFile).not.toHaveBeenCalled()
  })

  it('drops late reconcile response from first A+B run after B -> C -> B round-trip', async () => {
    let resolveFirst!: (value: ReconcileReport) => void
    const firstPromise = new Promise<ReconcileReport>((resolve) => {
      resolveFirst = resolve
    })
    mocks.reconcileFiles.mockReturnValueOnce(firstPromise)

    const { props } = renderPanel({ filePath: '/tmp/a.csv' })
    const rightInput = screen.getByPlaceholderText('选择或粘贴右侧文件路径')
    fireEvent.change(rightInput, { target: { value: '/tmp/b.csv' } })
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))
    await waitFor(() => expect(mocks.reconcileFiles).toHaveBeenCalledTimes(1))

    fireEvent.change(rightInput, { target: { value: '/tmp/c.csv' } })
    fireEvent.change(rightInput, { target: { value: '/tmp/b.csv' } })

    resolveFirst(reportFixture({ leftFile: '/tmp/a.csv', rightFile: '/tmp/b.csv' }))
    await Promise.resolve()
    await Promise.resolve()
    expect(screen.queryByRole('button', { name: /导出报告 \(\.md\)/ })).not.toBeInTheDocument()
    expect(props.onNotify).not.toHaveBeenCalled()
  })

  it('invalidates previous reconcile report immediately when re-running fails on the same inputs', async () => {
    let resolveSave!: (value: string | null) => void
    const savePromise = new Promise<string | null>((resolve) => {
      resolveSave = resolve
    })
    mocks.reconcileFiles
      .mockResolvedValueOnce(reportFixture({ leftFile: '/tmp/a.csv', rightFile: '/tmp/b.csv' }))
      .mockRejectedValueOnce(new Error('文件读取失败'))
    mocks.pickSavePath.mockReturnValueOnce(savePromise)

    renderPanel({ filePath: '/tmp/a.csv' })
    const rightInput = screen.getByPlaceholderText('选择或粘贴右侧文件路径')
    fireEvent.change(rightInput, { target: { value: '/tmp/b.csv' } })
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /导出报告 \(\.md\)/ })).toBeInTheDocument(),
    )

    // 先打开第一次报告的导出弹窗，再发起第二次同参数对账并失败：旧报告必须立即消失且不能导出
    fireEvent.click(screen.getByRole('button', { name: /导出报告 \(\.md\)/ }))
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))
    await waitFor(() => expect(mocks.reconcileFiles).toHaveBeenCalledTimes(2))
    expect(screen.queryByRole('button', { name: /导出报告 \(\.md\)/ })).not.toBeInTheDocument()

    resolveSave('/tmp/stale-after-failed-rerun.md')
    await Promise.resolve()
    await Promise.resolve()
    expect(mocks.writeTextFile).not.toHaveBeenCalled()
  })

  it('invalidates previous reconcile report when re-picking the exact same right file path', async () => {
    let resolveSave!: (value: string | null) => void
    const savePromise = new Promise<string | null>((resolve) => {
      resolveSave = resolve
    })
    mocks.reconcileFiles.mockResolvedValueOnce(
      reportFixture({ leftFile: '/tmp/a.csv', rightFile: '/tmp/b.csv' }),
    )
    mocks.pickLocalFile.mockResolvedValueOnce('/tmp/b.csv')
    mocks.pickSavePath.mockReturnValueOnce(savePromise)

    renderPanel({ filePath: '/tmp/a.csv' })
    const rightInput = screen.getByPlaceholderText('选择或粘贴右侧文件路径')
    fireEvent.change(rightInput, { target: { value: '/tmp/b.csv' } })
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /导出报告 \(\.md\)/ })).toBeInTheDocument(),
    )

    // 打开导出弹窗，再通过文件选择器重新选择同路径 /tmp/b.csv（磁盘内容已更新）
    fireEvent.click(screen.getByRole('button', { name: /导出报告 \(\.md\)/ }))
    fireEvent.click(screen.getByText('选择', { selector: 'button' }))
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: /导出报告 \(\.md\)/ })).not.toBeInTheDocument(),
    )

    resolveSave('/tmp/stale-same-right-path.md')
    await Promise.resolve()
    await Promise.resolve()
    expect(mocks.writeTextFile).not.toHaveBeenCalled()
  })
})
