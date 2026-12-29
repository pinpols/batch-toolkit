import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import {
  TransformAlignTab,
  type TransformAlignTabProps,
} from '@/features/transform/TransformAlignTab'

const mocks = vi.hoisted(() => ({
  pickLocalDirectory: vi.fn(),
  pickSavePath: vi.fn(),
  revealInFolder: vi.fn(),
  alignDelimitedFile: vi.fn(),
  checkOrAlignFixedWidth: vi.fn(),
  convertFixedDelimited: vi.fn(),
  splitByColumn: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  pickLocalDirectory: (...args: unknown[]) => mocks.pickLocalDirectory(...args),
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  revealInFolder: (...args: unknown[]) => mocks.revealInFolder(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

vi.mock('@/lib/ipcOps', () => ({
  alignDelimitedFile: (...args: unknown[]) => mocks.alignDelimitedFile(...args),
  checkOrAlignFixedWidth: (...args: unknown[]) => mocks.checkOrAlignFixedWidth(...args),
  convertFixedDelimited: (...args: unknown[]) => mocks.convertFixedDelimited(...args),
  splitByColumn: (...args: unknown[]) => mocks.splitByColumn(...args),
}))

function renderTab(overrides: Partial<TransformAlignTabProps> = {}) {
  const props: TransformAlignTabProps = {
    filePath: '/tmp/orders.csv',
    delimiter: '|',
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
  const result = render(<TransformAlignTab {...props} />)
  return { ...result, props }
}

describe('TransformAlignTab (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('aligns delimited columns with configured padding and overflow policy', async () => {
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/orders.aligned.csv')
    mocks.alignDelimitedFile.mockResolvedValueOnce({
      sourcePath: '/tmp/orders.csv',
      outputPath: '/tmp/orders.aligned.csv',
      totalLines: 120000,
      unchangedLines: 119800,
      paddedLines: 150,
      overflowFixedLines: 50,
      invalidUtf8Lines: 0,
      elapsedMs: 420,
    })
    const { props } = renderTab()

    fireEvent.change(screen.getByLabelText('期望列数'), { target: { value: '5' } })
    fireEvent.change(screen.getByLabelText('缺列填充值（默认空）'), {
      target: { value: 'NULL' },
    })
    fireEvent.change(screen.getByLabelText('多列修复策略'), {
      target: { value: 'TRUNCATE' },
    })
    fireEvent.click(screen.getByLabelText('保留首行表头'))
    fireEvent.click(screen.getByRole('button', { name: /对齐输出/ }))

    await waitFor(() => expect(mocks.alignDelimitedFile).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('/tmp/orders.aligned.csv')
    expect(mocks.alignDelimitedFile.mock.calls[0][0]).toBe('align-test')
    expect(mocks.alignDelimitedFile.mock.calls[0][1]).toBe('/tmp/orders.csv')
    expect(mocks.alignDelimitedFile.mock.calls[0][2]).toBe('/tmp/orders.aligned.csv')
    expect(mocks.alignDelimitedFile.mock.calls[0][3]).toEqual({
      delimiter: '|',
      expectedColumns: 5,
      csvQuoted: true,
      keepHeader: false,
      padValue: 'NULL',
      overflowPolicy: 'TRUNCATE',
    })
    expect(await screen.findByText('补列 150 · 多列修复 50 · 420ms')).toBeInTheDocument()
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'align-test',
      '正在流式对齐分隔符列数…',
      '/tmp/orders.csv',
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('align-test', {
      status: 'success',
      summary: '列数对齐完成：补列 150 行，多列修复 50 行',
      outputPath: '/tmp/orders.aligned.csv',
    })
    expect(props.onNotify).toHaveBeenCalledWith('info', '列数对齐完成：补列 150 行，多列修复 50 行')

    fireEvent.click(screen.getByRole('button', { name: '定位文件' }))
    expect(mocks.revealInFolder).toHaveBeenCalledWith('/tmp/orders.aligned.csv')
  })

  it('detects/aligns fixed-width files and converts between fixed and delimited formats', async () => {
    mocks.pickSavePath
      .mockResolvedValueOnce('/tmp/orders.fixed_aligned.csv')
      .mockResolvedValueOnce('/tmp/orders.to_fixed.csv')
    mocks.checkOrAlignFixedWidth
      .mockResolvedValueOnce({
        sourcePath: '/tmp/orders.csv',
        outputPath: null,
        expectedLineBytes: 40,
        totalLines: 120000,
        validLines: 119900,
        shortLines: 60,
        longLines: 40,
        fixedLines: 0,
        issues: [],
        elapsedMs: 380,
      })
      .mockResolvedValueOnce({
        sourcePath: '/tmp/orders.csv',
        outputPath: '/tmp/orders.fixed_aligned.csv',
        expectedLineBytes: 40,
        totalLines: 120000,
        validLines: 119900,
        shortLines: 60,
        longLines: 40,
        fixedLines: 100,
        issues: [],
        elapsedMs: 380,
      })
    mocks.convertFixedDelimited.mockResolvedValueOnce({
      sourcePath: '/tmp/orders.csv',
      outputPath: '/tmp/orders.to_fixed.csv',
      processedLines: 120000,
      truncatedFields: 12,
      elapsedMs: 460,
    })
    const { props } = renderTab()

    // 清空首字段名验证 col 兜底与宽度兜底
    const nameInputs = screen.getAllByDisplayValue('acct_no')
    fireEvent.change(nameInputs[0], { target: { value: '  ' } })
    fireEvent.click(screen.getByRole('button', { name: '仅检测定长字节宽' }))
    await waitFor(() => expect(mocks.checkOrAlignFixedWidth).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).not.toHaveBeenCalled()
    expect(mocks.checkOrAlignFixedWidth.mock.calls[0][2]).toBeNull()
    expect(mocks.checkOrAlignFixedWidth.mock.calls[0][3]).toEqual({
      fields: [
        { name: 'col', width: 16, align: 'LEFT', padChar: ' ' },
        { name: 'cust_name', width: 12, align: 'LEFT', padChar: ' ' },
        { name: 'amount', width: 12, align: 'RIGHT', padChar: '0' },
      ],
      encoding: 'GBK',
      truncateOverflow: true,
      maxIssues: 30,
    })
    expect(await screen.findByText('期望行宽 40B')).toBeInTheDocument()
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '定长检测完成（期望 40B）：合格 119900 行，偏短 60，偏长 40',
    )

    fireEvent.click(screen.getByRole('button', { name: '检测并输出对齐文件' }))
    await waitFor(() => expect(mocks.checkOrAlignFixedWidth).toHaveBeenCalledTimes(2))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('/tmp/orders.fixed_aligned.csv')
    expect(mocks.checkOrAlignFixedWidth.mock.calls[1][2]).toBe('/tmp/orders.fixed_aligned.csv')
    expect(await screen.findByText('已修复 100 行')).toBeInTheDocument()

    fireEvent.change(screen.getByDisplayValue('定长 → 分隔符'), {
      target: { value: 'DELIMITED_TO_FIXED' },
    })
    fireEvent.click(screen.getByRole('button', { name: '执行互转' }))
    await waitFor(() => expect(mocks.convertFixedDelimited).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenLastCalledWith('/tmp/orders.to_fixed.csv')
    expect(mocks.convertFixedDelimited.mock.calls[0][3]).toMatchObject({
      direction: 'DELIMITED_TO_FIXED',
      delimiter: '|',
      encoding: 'GBK',
      csvQuoted: true,
      hasHeader: true,
      trimPadding: true,
    })
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '互转完成：处理 120000 行，超长安全截断 12 字段',
    )
  })

  it('splits files by column value into groups and reveals the output directory', async () => {
    mocks.pickLocalDirectory.mockResolvedValueOnce('/tmp/grouped')
    mocks.splitByColumn.mockResolvedValueOnce({
      sourcePath: '/tmp/orders.csv',
      outputDir: '/tmp/grouped',
      totalDataLines: 119999,
      groupCount: 3,
      groups: [
        { key: '北京', path: '/tmp/grouped/group_北京.csv', lines: 39999 },
        { key: '上海', path: '/tmp/grouped/group_上海.csv', lines: 40000 },
        { key: '深圳', path: '/tmp/grouped/group_深圳.csv', lines: 40000 },
      ],
      elapsedMs: 520,
    })
    const { props } = renderTab()

    fireEvent.change(screen.getByLabelText('分组列号（从 1 开始）'), {
      target: { value: '2' },
    })
    fireEvent.change(screen.getByLabelText('输出文件名前缀'), {
      target: { value: 'tenant_' },
    })
    fireEvent.click(screen.getByLabelText('首行为表头（自动写入每个分组文件首行）'))
    fireEvent.click(screen.getByRole('button', { name: /分组拆分/ }))

    await waitFor(() => expect(mocks.splitByColumn).toHaveBeenCalledTimes(1))
    expect(mocks.pickLocalDirectory).toHaveBeenCalledTimes(1)
    expect(mocks.splitByColumn.mock.calls[0][3]).toEqual({
      delimiter: '|',
      columnIndex: 2,
      csvQuoted: true,
      hasHeader: false,
      filePrefix: 'tenant_',
      maxOpenFiles: 64,
    })
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '分组拆分完成：共生成 3 个分组文件（119999 行数据）',
    )
    expect(screen.getByText('已拆出 3 组')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '打开输出目录' }))
    expect(mocks.revealInFolder).toHaveBeenCalledWith('/tmp/grouped')
  })

  it('clears reports when switching to another file path', async () => {
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/orders.aligned.csv')
    mocks.alignDelimitedFile.mockResolvedValueOnce({
      sourcePath: '/tmp/orders.csv',
      outputPath: '/tmp/orders.aligned.csv',
      totalLines: 10,
      unchangedLines: 8,
      paddedLines: 2,
      overflowFixedLines: 0,
      invalidUtf8Lines: 0,
      elapsedMs: 12,
    })
    const { rerender, props } = renderTab()
    fireEvent.click(screen.getByRole('button', { name: /对齐输出/ }))
    expect(await screen.findByText('补列 2 · 多列修复 0 · 12ms')).toBeInTheDocument()

    rerender(<TransformAlignTab {...props} filePath="/tmp/other.csv" />)
    expect(screen.queryByText('补列 2 · 多列修复 0 · 12ms')).not.toBeInTheDocument()
  })
})
