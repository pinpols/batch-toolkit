import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { MaskMockPanel, type MaskMockPanelProps } from '@/features/maskMock/MaskMockPanel'

const mocks = vi.hoisted(() => ({
  maskFile: vi.fn(),
  generateMockFile: vi.fn(),
  pickSavePath: vi.fn(),
  writeTextFile: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  maskFile: (...args: unknown[]) => mocks.maskFile(...args),
  generateMockFile: (...args: unknown[]) => mocks.generateMockFile(...args),
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

function renderPanel(overrides: Partial<MaskMockPanelProps> = {}) {
  const props: MaskMockPanelProps = {
    filePath: '/tmp/no_header.csv',
    delimiter: ',',
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
  const result = render(<MaskMockPanel {...props} />)
  return { ...result, props }
}

describe('MaskMockPanel (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('passes hasHeader=false when unchecked and warns when 0 cells masked', async () => {
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/out.masked.csv')
    mocks.maskFile.mockResolvedValueOnce({
      outputPath: '/tmp/out.masked.csv',
      chkPath: null,
      totalLines: 2,
      maskedCells: 0,
      elapsedMs: 1,
    })
    const { props } = renderPanel()

    fireEvent.click(screen.getByLabelText('首行为表头（跳过首行）'))
    fireEvent.click(screen.getByRole('button', { name: /开始脱敏/ }))

    await waitFor(() => expect(mocks.maskFile).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('/tmp/no_header.masked.csv')
    const options = mocks.maskFile.mock.calls[0][2] as { hasHeader: boolean }
    expect(options.hasHeader).toBe(false)
    expect(options).toMatchObject({
      outputPath: '/tmp/out.masked.csv',
      delimiter: ',',
      csvQuoted: true,
      generateChk: true,
      rules: [
        { columnIndex: 2, strategy: 'NAME' },
        { columnIndex: 3, strategy: 'PHONE' },
        { columnIndex: 4, strategy: 'BANK_CARD' },
      ],
    })
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'mask-test',
      '正在流式执行多列敏感字段离线脱敏…',
      '/tmp/no_header.csv',
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('mask-test', {
      status: 'error',
      summary:
        '脱敏完成但命中 0 个单元格（共 2 行），请检查列号（0-based）或是否误勾了「首行为表头」',
      outputPath: '/tmp/out.masked.csv',
    })
    expect(props.onNotify).toHaveBeenCalledWith(
      'error',
      '脱敏完成但命中 0 个单元格（共 2 行），请检查列号（0-based）或是否误勾了「首行为表头」',
    )
  })

  it('supports rule editing, successful masking and audit report export', async () => {
    mocks.pickSavePath
      .mockResolvedValueOnce('/tmp/out.masked.csv')
      .mockResolvedValueOnce('/tmp/mask-audit-report.md')
    mocks.maskFile.mockResolvedValueOnce({
      outputPath: '/tmp/out.masked.csv',
      chkPath: '/tmp/out.masked.csv.chk',
      totalLines: 100,
      maskedCells: 297,
      elapsedMs: 5,
    })
    mocks.writeTextFile.mockResolvedValueOnce(undefined)
    const { props } = renderPanel()

    fireEvent.click(screen.getByRole('button', { name: /添加脱敏列/ }))
    expect(screen.getAllByTitle('删除规则')).toHaveLength(4)
    fireEvent.click(screen.getAllByTitle('删除规则')[3])
    expect(screen.getAllByTitle('删除规则')).toHaveLength(3)

    fireEvent.click(screen.getByRole('button', { name: /开始脱敏/ }))
    await waitFor(() => expect(mocks.maskFile).toHaveBeenCalledTimes(1))
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '脱敏完成：已脱敏 297 个单元格 → /tmp/out.masked.csv',
    )
    expect(screen.getByText('脱敏 297 处')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /导出审计报告/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    const [target, content] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(target).toBe('/tmp/mask-audit-report.md')
    expect(content).toContain('# OttoK 离线脱敏合规审计摘要')
    expect(content).toContain('- 源文件：`/tmp/no_header.csv`')
    expect(content).toContain('- 列 `2` → `NAME`')
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '脱敏合规审计报告已导出至：/tmp/mask-audit-report.md',
    )
  })

  it('generates fixed-width mock data with bad rows and custom row count', async () => {
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/mock_orders.dat')
    mocks.generateMockFile.mockResolvedValueOnce({
      outputPath: '/tmp/mock_orders.dat',
      chkPath: '/tmp/mock_orders.dat.chk',
      totalLines: 100000,
      injectedBadLines: 1000,
      byteSize: 4_900_000,
      elapsedMs: 10,
    })
    const { props } = renderPanel({ delimiter: ';' })

    fireEvent.change(screen.getByLabelText('输出格式'), {
      target: { value: 'FIXED_WIDTH' },
    })
    fireEvent.click(screen.getByRole('button', { name: '10 万行' }))
    fireEvent.change(screen.getByLabelText('每隔多少行插入 1 条异常行（0 为不插入）'), {
      target: { value: '100' },
    })
    fireEvent.click(screen.getByRole('button', { name: /生成样本/ }))

    await waitFor(() => expect(mocks.generateMockFile).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('mock_orders.dat')
    expect(mocks.generateMockFile.mock.calls[0][0]).toBe('mock-test')
    expect(mocks.generateMockFile.mock.calls[0][1]).toEqual({
      outputPath: '/tmp/mock_orders.dat',
      format: 'FIXED_WIDTH',
      rowCount: 100000,
      delimiter: ';',
      badRowEvery: 100,
      generateChk: true,
    })
    // 仿真造数为纯合成输出，必须显式传 inputPath=null，绝不借用当前打开的文件路径
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'mock-test',
      '正在流式生成 100,000 行仿真测试文件…',
      null,
    )
    expect(props.onNotify).toHaveBeenCalledWith('info', '仿真文件已生成：4.67 MB（共 100,000 行）')
    expect(screen.getByText('注入坏行 1000')).toBeInTheDocument()
  })

  it('exports the exact applied mask rules snapshot and clears stale mask report on file switch', async () => {
    mocks.pickSavePath
      .mockResolvedValueOnce('/tmp/a.masked.csv')
      .mockResolvedValueOnce('/tmp/mask-audit-report.md')
    mocks.maskFile.mockResolvedValueOnce({
      outputPath: '/tmp/a.masked.csv',
      chkPath: '/tmp/a.masked.csv.chk',
      totalLines: 100,
      maskedCells: 300,
      elapsedMs: 12,
    })
    mocks.writeTextFile.mockResolvedValueOnce(undefined)

    const { rerender, props } = renderPanel({ filePath: '/tmp/a.csv' })
    fireEvent.click(screen.getByRole('button', { name: /开始脱敏/ }))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /审计报告/ })).toBeInTheDocument(),
    )

    // 脱敏完成后修改表单规则：导出审计报告仍应记录实际执行脱敏时的规则（3 条），而非新增的 REDACT
    fireEvent.click(screen.getByRole('button', { name: /添加脱敏列/ }))
    fireEvent.click(screen.getByRole('button', { name: /审计报告/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    const [, content] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(content).toContain('/tmp/a.csv')
    expect(content).not.toContain('REDACT')

    // 切换文件 B 后旧脱敏报告与审计按钮必须立即失效
    rerender(<MaskMockPanel {...props} filePath="/tmp/b.csv" />)
    expect(screen.queryByRole('button', { name: /审计报告/ })).not.toBeInTheDocument()
  })

  it('does not resurrect stale mask report or export it after A -> B -> A round-trip and drops late mask response', async () => {
    let resolveSave!: (value: string | null) => void
    const savePromise = new Promise<string | null>((resolve) => {
      resolveSave = resolve
    })
    let resolveLateMask!: (value: unknown) => void
    const lateMaskPromise = new Promise((resolve) => {
      resolveLateMask = resolve
    })
    mocks.pickSavePath
      .mockResolvedValueOnce('/tmp/a.masked.csv')
      .mockReturnValueOnce(savePromise)
      .mockResolvedValueOnce('/tmp/a2.masked.csv')
    mocks.maskFile
      .mockResolvedValueOnce({
        outputPath: '/tmp/a.masked.csv',
        chkPath: null,
        totalLines: 10,
        maskedCells: 20,
        elapsedMs: 5,
      })
      .mockReturnValueOnce(lateMaskPromise)

    const { rerender, props } = renderPanel({ filePath: '/tmp/a.csv' })
    fireEvent.click(screen.getByRole('button', { name: /开始脱敏/ }))
    await waitFor(() => expect(screen.getByText('脱敏 20 处')).toBeInTheDocument())

    // 打开审计导出弹窗后 A -> B -> A：旧报告不能复活且不能写出
    fireEvent.click(screen.getByRole('button', { name: /导出审计报告/ }))
    rerender(<MaskMockPanel {...props} filePath="/tmp/b.csv" />)
    rerender(<MaskMockPanel {...props} filePath="/tmp/a.csv" />)
    expect(screen.queryByText('脱敏 20 处')).not.toBeInTheDocument()

    resolveSave('/tmp/stale-mask-audit.md')
    await Promise.resolve()
    await Promise.resolve()
    expect(mocks.writeTextFile).not.toHaveBeenCalled()

    // 在 A 上发起新一轮脱敏，期间 A -> B -> A，迟到响应必须丢弃
    fireEvent.click(screen.getByRole('button', { name: /开始脱敏/ }))
    await waitFor(() => expect(mocks.maskFile).toHaveBeenCalledTimes(2))
    rerender(<MaskMockPanel {...props} filePath="/tmp/b.csv" />)
    rerender(<MaskMockPanel {...props} filePath="/tmp/a.csv" />)

    resolveLateMask({
      outputPath: '/tmp/a2.masked.csv',
      chkPath: null,
      totalLines: 10,
      maskedCells: 99,
      elapsedMs: 5,
    })
    await Promise.resolve()
    await Promise.resolve()
    expect(screen.queryByText('脱敏 99 处')).not.toBeInTheDocument()
  })

  it('invalidates previous mask report immediately when re-running mask fails on the same file', async () => {
    mocks.pickSavePath
      .mockResolvedValueOnce('/tmp/a.masked.csv')
      .mockResolvedValueOnce('/tmp/a2.masked.csv')
    mocks.maskFile
      .mockResolvedValueOnce({
        outputPath: '/tmp/a.masked.csv',
        chkPath: null,
        totalLines: 10,
        maskedCells: 25,
        elapsedMs: 5,
      })
      .mockRejectedValueOnce(new Error('磁盘已满'))

    renderPanel({ filePath: '/tmp/a.csv' })
    fireEvent.click(screen.getByRole('button', { name: /开始脱敏/ }))
    await waitFor(() => expect(screen.getByText('脱敏 25 处')).toBeInTheDocument())

    fireEvent.click(screen.getByRole('button', { name: /开始脱敏/ }))
    await waitFor(() => expect(mocks.maskFile).toHaveBeenCalledTimes(2))
    expect(screen.queryByText('脱敏 25 处')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /导出审计报告/ })).not.toBeInTheDocument()
  })
})
