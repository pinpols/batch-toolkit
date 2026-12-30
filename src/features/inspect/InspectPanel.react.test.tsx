import { StrictMode } from 'react'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { InspectPanel, type InspectPanelProps } from '@/features/inspect/InspectPanel'
import type { FileInspectReport, FileSniffResult } from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  inspectFile: vi.fn(),
  inspectGzip: vi.fn(),
  inspectJsonl: vi.fn(),
  pickSavePath: vi.fn(),
  validateRules: vi.fn(),
  writeTextFile: vi.fn(),
  inferSchema: vi.fn(),
  inspectDirectory: vi.fn(),
  pickLocalDirectory: vi.fn(),
  pickLocalFile: vi.fn(),
  profileFile: vi.fn(),
  readTextFile: vi.fn(),
  validateSchema: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  inspectFile: (...args: unknown[]) => mocks.inspectFile(...args),
  inspectGzip: (...args: unknown[]) => mocks.inspectGzip(...args),
  inspectJsonl: (...args: unknown[]) => mocks.inspectJsonl(...args),
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  validateRules: (...args: unknown[]) => mocks.validateRules(...args),
  writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
  inferSchema: (...args: unknown[]) => mocks.inferSchema(...args),
  inspectDirectory: (...args: unknown[]) => mocks.inspectDirectory(...args),
  pickLocalDirectory: (...args: unknown[]) => mocks.pickLocalDirectory(...args),
  pickLocalFile: (...args: unknown[]) => mocks.pickLocalFile(...args),
  profileFile: (...args: unknown[]) => mocks.profileFile(...args),
  readTextFile: (...args: unknown[]) => mocks.readTextFile(...args),
  validateSchema: (...args: unknown[]) => mocks.validateSchema(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

function sniffFixture(overrides: Partial<FileSniffResult> = {}): FileSniffResult {
  return {
    fileName: 'bad.csv',
    byteSize: 1024,
    isChkFile: false,
    pairedChkPath: '/tmp/bad.csv.chk',
    pairedDataPath: null,
    hasUtf8Bom: false,
    lineEnding: 'LF',
    suggestedDelimiter: ',',
    suggestedFixedByteWidth: null,
    estimatedColumns: 5,
    sampleLines: 4,
    ...overrides,
  }
}

function reportFixture(overrides: Partial<FileInspectReport> = {}): FileInspectReport {
  return {
    fileName: 'bad.csv',
    byteSize: 1024,
    lineCount: 4,
    blankLines: 0,
    sha256: 'b'.repeat(64),
    hasUtf8Bom: false,
    lineEnding: 'LF',
    invalidUtf8Lines: 0,
    formatMismatchLines: 1,
    expectedColumns: 5,
    elapsedMs: 18,
    throughputMbS: 12.5,
    issues: [
      {
        lineNumber: 4,
        kind: 'COLUMN_COUNT_MISMATCH',
        detail: '第 4 行期望 5 列，实际 3 列',
      },
    ],
    healthy: false,
    ...overrides,
  }
}

function renderInspect(overrides: Partial<InspectPanelProps> = {}): {
  props: InspectPanelProps
  rerenderPanel: (next: Partial<InspectPanelProps>) => void
} {
  const props: InspectPanelProps = {
    filePath: '/tmp/bad.csv',
    sniff: sniffFixture(),
    busy: false,
    onJumpToLine: vi.fn(),
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
  const { rerender } = render(<InspectPanel {...props} />)
  return {
    props,
    rerenderPanel: (next) => {
      Object.assign(props, next)
      rerender(<InspectPanel {...props} />)
    },
  }
}

describe('InspectPanel (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('auto-inspects small CSVs once, jumps from issue row, and exports MD report', async () => {
    mocks.inspectFile.mockResolvedValue(reportFixture())
    mocks.pickSavePath.mockResolvedValue('/tmp/out.md')
    mocks.writeTextFile.mockResolvedValue(undefined)
    const onJumpToLine = vi.fn()
    const onTaskStart = vi.fn()
    const onTaskEnd = vi.fn()
    const onNotify = vi.fn()
    renderInspect({ onJumpToLine, onTaskStart, onTaskEnd, onNotify })

    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(1))
    expect(onTaskStart).toHaveBeenCalledWith('inspect-test', '正在流式预检大文件…', '/tmp/bad.csv')
    expect(mocks.inspectFile.mock.calls[0][0]).toBe('inspect-test')
    expect(mocks.inspectFile.mock.calls[0][1]).toBe('/tmp/bad.csv')
    expect(mocks.inspectFile.mock.calls[0][2]).toEqual({
      delimiter: ',',
      csvQuoted: true,
      fixedByteWidth: null,
      maxIssues: 50,
      skipHeaderLines: 0,
      skipFooterLines: 0,
    })

    await waitFor(() => expect(onNotify).toHaveBeenCalledWith('info', '预检完成：发现 1 处异常'))
    expect(onTaskEnd).toHaveBeenCalledWith('inspect-test', {
      status: 'success',
      summary: '预检完成：发现 1 处异常',
    })
    expect(screen.getByText('第 4 行期望 5 列，实际 3 列')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '4' }))
    expect(onJumpToLine).toHaveBeenCalledWith(4)

    fireEvent.click(screen.getByRole('button', { name: /导出 MD/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    const [target, content] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(target).toBe('/tmp/out.md')
    expect(content).toContain('# OttoK 文件预检报告 — bad.csv')
    expect(content).toContain('COLUMN_COUNT_MISMATCH')
    await waitFor(() =>
      expect(onNotify).toHaveBeenCalledWith('info', '预检报告已导出至：/tmp/out.md'),
    )
  })

  it('does not duplicate auto-inspection under StrictMode double effects', async () => {
    mocks.inspectFile.mockResolvedValue(reportFixture())
    const props: InspectPanelProps = {
      filePath: '/tmp/bad.csv',
      sniff: sniffFixture(),
      busy: false,
      onJumpToLine: vi.fn(),
      onTaskStart: vi.fn(),
      onTaskProgress: vi.fn(),
      onTaskEnd: vi.fn(),
      onNotify: vi.fn(),
    }
    render(
      <StrictMode>
        <InspectPanel {...props} />
      </StrictMode>,
    )
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(1))
    await waitFor(() => expect(screen.getByText('第 4 行期望 5 列，实际 3 列')).toBeInTheDocument())
    expect(mocks.inspectFile).toHaveBeenCalledTimes(1)
  })

  it('drops late inspection responses from the previous file after a sniff change', async () => {
    let resolveOld!: (value: FileInspectReport) => void
    const oldPromise = new Promise<FileInspectReport>((resolve) => {
      resolveOld = resolve
    })
    mocks.inspectFile
      .mockReturnValueOnce(oldPromise)
      .mockResolvedValueOnce(reportFixture({ fileName: 'new.csv', sha256: 'c'.repeat(64) }))
    const { rerenderPanel } = renderInspect()

    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(1))
    rerenderPanel({
      filePath: '/tmp/new.csv',
      sniff: sniffFixture({ fileName: 'new.csv', suggestedDelimiter: '|' }),
    })
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(2))
    await waitFor(() => expect(screen.getByText(`SHA-256: ${'c'.repeat(64)}`)).toBeInTheDocument())
    expect(mocks.inspectFile.mock.calls[1][2]).toMatchObject({ delimiter: '|' })

    await act(async () => {
      resolveOld(reportFixture({ fileName: 'old.csv', sha256: 'd'.repeat(64) }))
      await Promise.resolve()
    })

    expect(screen.queryByText(`SHA-256: ${'d'.repeat(64)}`)).not.toBeInTheDocument()
    expect(screen.getByText(`SHA-256: ${'c'.repeat(64)}`)).toBeInTheDocument()
  })

  it('auto-inspects a newly selected small file once busy clears instead of dropping it', async () => {
    mocks.inspectFile.mockResolvedValue(
      reportFixture({ fileName: 'b.csv', sha256: 'e'.repeat(64) }),
    )
    const { rerenderPanel } = renderInspect({
      filePath: '/tmp/a.csv',
      sniff: sniffFixture({ fileName: 'a.csv', byteSize: 512 }),
      busy: true,
    })

    // 忙碌期间切换到小文件 B：不能提前标记 B 已处理
    const sniffB = sniffFixture({ fileName: 'b.csv', byteSize: 256 })
    rerenderPanel({
      filePath: '/tmp/b.csv',
      sniff: sniffB,
      busy: true,
    })
    expect(mocks.inspectFile).not.toHaveBeenCalled()

    // 任务 A 结束（busy=false）后应自动对小文件 B 启动预检
    rerenderPanel({
      filePath: '/tmp/b.csv',
      sniff: sniffB,
      busy: false,
    })
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(1))
    expect(mocks.inspectFile.mock.calls[0][1]).toBe('/tmp/b.csv')
    await waitFor(() => expect(screen.getByText(`SHA-256: ${'e'.repeat(64)}`)).toBeInTheDocument())
  })

  it('clears gzip inspect report immediately when switching from .gz to another file', async () => {
    mocks.inspectGzip.mockResolvedValueOnce({
      fileName: 'archive.csv.gz',
      compressedBytes: 512,
      uncompressedBytes: 2048,
      compressedSha256: 'a'.repeat(64),
      uncompressedSha256: 'b'.repeat(64),
      lineCount: 20,
      healthy: true,
      invalidUtf8Lines: 0,
      formatMismatchLines: 0,
      issues: [],
      elapsedMs: 18,
    })

    const { rerenderPanel } = renderInspect({
      filePath: '/tmp/archive.csv.gz',
      sniff: sniffFixture({ fileName: 'archive.csv.gz', byteSize: 30_000_000 }),
    })

    fireEvent.click(screen.getByRole('button', { name: /检查 \.gz 压缩包/ }))
    await waitFor(() => expect(screen.getByText(/压缩态 SHA-256/)).toBeInTheDocument())

    // 切换到普通 CSV：旧 .gz 报告卡片必须立即消失
    rerenderPanel({
      filePath: '/tmp/plain.csv',
      sniff: sniffFixture({ fileName: 'plain.csv', byteSize: 30_000_000 }),
    })
    expect(screen.queryByText(/压缩态 SHA-256/)).not.toBeInTheDocument()
  })

  it('does not resurrect stale inspect report or accept late rules report after A -> B -> A with null sniff', async () => {
    let resolveLateRules!: (value: unknown) => void
    const lateRulesPromise = new Promise((resolve) => {
      resolveLateRules = resolve
    })
    mocks.inspectFile.mockResolvedValueOnce(reportFixture({ sha256: '1'.repeat(64) }))
    mocks.validateRules.mockReturnValueOnce(lateRulesPromise)

    const { rerenderPanel } = renderInspect({
      filePath: '/tmp/a.csv',
      sniff: null,
    })

    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    await waitFor(() => expect(screen.getByText(`SHA-256: ${'1'.repeat(64)}`)).toBeInTheDocument())

    // sniff 为 null（例如关联数据文件识别失败）时发生 A -> B -> A：旧报告绝不能复活
    rerenderPanel({ filePath: '/tmp/b.csv', sniff: null })
    rerenderPanel({ filePath: '/tmp/a.csv', sniff: null })
    expect(screen.queryByText(`SHA-256: ${'1'.repeat(64)}`)).not.toBeInTheDocument()

    // 在 A 上发起规则核对期间发生 A -> B -> A：迟到结果必须丢弃
    fireEvent.click(screen.getByRole('button', { name: /开始核对/ }))
    await waitFor(() => expect(mocks.validateRules).toHaveBeenCalledTimes(1))
    rerenderPanel({ filePath: '/tmp/b.csv', sniff: null })
    rerenderPanel({ filePath: '/tmp/a.csv', sniff: null })

    await act(async () => {
      resolveLateRules({
        passed: true,
        dataRecords: 100,
        amountSum: '999.99',
        violationCount: 0,
        violations: [],
      })
      await Promise.resolve()
    })
    expect(screen.queryByText(/999\.99/)).not.toBeInTheDocument()
  })

  it('invalidates previous inspect report immediately when re-running inspect fails on the same file', async () => {
    mocks.inspectFile
      .mockResolvedValueOnce(reportFixture({ sha256: '2'.repeat(64) }))
      .mockRejectedValueOnce(new Error('磁盘读取失败'))

    renderInspect({ filePath: '/tmp/a.csv', sniff: null })
    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    await waitFor(() => expect(screen.getByText(`SHA-256: ${'2'.repeat(64)}`)).toBeInTheDocument())

    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(2))
    expect(screen.queryByText(`SHA-256: ${'2'.repeat(64)}`)).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /导出 MD/ })).not.toBeInTheDocument()
  })

  it('shows truncation warning banner and disables FileTemplate draft export for truncated profile reports', async () => {
    mocks.profileFile.mockResolvedValueOnce({
      filePath: '/tmp/wide.csv',
      totalRows: 42,
      columnCount: 1025,
      omittedColumns: 1023,
      truncatedHeaders: 2,
      elapsedMs: 16,
      columns: [
        {
          columnIndex: 0,
          name: 'col_0',
          nonEmptyCount: 42,
          emptyCount: 0,
          emptyRate: 0,
          minByteLen: 1,
          maxByteLen: 4,
          numericCount: 0,
          numericMin: null,
          numericMax: null,
          numericSum: null,
          distinctCapped: false,
          topValues: [],
        },
        {
          columnIndex: 1,
          name: 'col_1',
          nonEmptyCount: 42,
          emptyCount: 0,
          emptyRate: 0,
          minByteLen: 1,
          maxByteLen: 4,
          numericCount: 0,
          numericMin: null,
          numericMax: null,
          numericSum: null,
          distinctCapped: false,
          topValues: [],
        },
      ],
    })

    const onNotify = vi.fn()
    renderInspect({
      filePath: '/tmp/wide.csv',
      sniff: sniffFixture({ fileName: 'wide.csv', byteSize: 30_000_000 }),
      onNotify,
    })

    fireEvent.click(screen.getByRole('tab', { name: '列级画像' }))
    fireEvent.click(screen.getByRole('button', { name: /开始统计/ }))

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('画像已截断')
    expect(alert).toHaveTextContent('2 / 1025')
    expect(alert).toHaveTextContent('已省略 1023 列')
    expect(alert).toHaveTextContent('2 个超长表头已截断')

    const exportBtn = screen.getByRole('button', { name: /导出模板草案/ })
    expect(exportBtn).toBeDisabled()
    expect(exportBtn).toHaveAttribute('title', expect.stringContaining('2 / 1025'))
    expect(exportBtn).toHaveAttribute('title', expect.stringContaining('2 个超长表头已截断'))
    fireEvent.click(exportBtn)
    expect(mocks.pickSavePath).not.toHaveBeenCalled()
  })

  it('disables export on truncatedHeaders-only report and allows export on complete profile report', async () => {
    mocks.profileFile
      .mockResolvedValueOnce({
        filePath: '/tmp/header_trunc.csv',
        totalRows: 10,
        columnCount: 1,
        omittedColumns: 0,
        truncatedHeaders: 1,
        elapsedMs: 5,
        columns: [
          {
            columnIndex: 0,
            name: 'very_long_header…#12345678',
            nonEmptyCount: 10,
            emptyCount: 0,
            emptyRate: 0,
            minByteLen: 1,
            maxByteLen: 4,
            numericCount: 0,
            numericMin: null,
            numericMax: null,
            numericSum: null,
            distinctCapped: false,
            topValues: [],
          },
        ],
      })
      .mockResolvedValueOnce({
        filePath: '/tmp/header_trunc.csv',
        totalRows: 10,
        columnCount: 2,
        omittedColumns: 0,
        truncatedHeaders: 0,
        elapsedMs: 4,
        columns: [
          {
            columnIndex: 0,
            name: 'order_id',
            nonEmptyCount: 10,
            emptyCount: 0,
            emptyRate: 0,
            minByteLen: 4,
            maxByteLen: 8,
            numericCount: 0,
            numericMin: null,
            numericMax: null,
            numericSum: null,
            distinctCapped: false,
            topValues: [],
          },
          {
            columnIndex: 1,
            name: 'order_id',
            nonEmptyCount: 10,
            emptyCount: 0,
            emptyRate: 0,
            minByteLen: 4,
            maxByteLen: 8,
            numericCount: 0,
            numericMin: null,
            numericMax: null,
            numericSum: null,
            distinctCapped: false,
            topValues: [],
          },
        ],
      })
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/header_trunc.file-template.json')
    mocks.writeTextFile.mockResolvedValueOnce(undefined)

    const onNotify = vi.fn()
    renderInspect({
      filePath: '/tmp/header_trunc.csv',
      sniff: sniffFixture({ fileName: 'header_trunc.csv', byteSize: 30_000_000 }),
      onNotify,
    })

    fireEvent.click(screen.getByRole('tab', { name: '列级画像' }))
    fireEvent.click(screen.getByRole('button', { name: /开始统计/ }))

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('含 1 个超长表头已截断')

    const exportBtn = screen.getByRole('button', { name: /导出模板草案/ })
    expect(exportBtn).toBeDisabled()
    expect(exportBtn).toHaveAttribute('title', expect.stringContaining('1 个超长表头已截断'))
    expect(mocks.pickSavePath).not.toHaveBeenCalled()

    // 重新统计返回完整报告后，告警消失且导出恢复可用（含重名列自动去重）
    fireEvent.click(screen.getByRole('button', { name: /开始统计/ }))
    await waitFor(() => expect(screen.queryByRole('alert')).not.toBeInTheDocument())

    const enabledExportBtn = screen.getByRole('button', { name: /导出模板草案/ })
    expect(enabledExportBtn).toBeEnabled()
    fireEvent.click(enabledExportBtn)

    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    const [, writtenJson] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(writtenJson).toContain('"fieldName": "order_id"')
    expect(writtenJson).toContain('"fieldName": "order_id_2"')
  })

  it('reports progress and records cancelled outcome without rendering report when scan A is cancelled', async () => {
    mocks.inspectFile.mockImplementationOnce(
      (
        _taskId: string,
        _filePath: string,
        _opts: unknown,
        onProgress?: (p: {
          bytesProcessed: number
          totalBytes: number
          linesProcessed: number
          throughputMbS: number
          done: boolean
        }) => void,
      ) => {
        onProgress?.({
          bytesProcessed: 4_194_304,
          totalBytes: 30_000_000,
          linesProcessed: 5000,
          throughputMbS: 120,
          done: false,
        })
        return Promise.reject(new Error('任务已被用户取消'))
      },
    )

    const onTaskProgress = vi.fn()
    const onTaskEnd = vi.fn()
    const onNotify = vi.fn()
    renderInspect({
      filePath: '/tmp/large-a.csv',
      sniff: sniffFixture({ fileName: 'large-a.csv', byteSize: 30_000_000 }),
      onTaskProgress,
      onTaskEnd,
      onNotify,
    })

    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    await waitFor(() =>
      expect(onTaskEnd).toHaveBeenCalledWith('inspect-test', {
        status: 'cancelled',
        summary: '任务已被用户取消',
      }),
    )
    expect(onTaskProgress).toHaveBeenCalledWith(
      'inspect-test',
      expect.objectContaining({ bytesProcessed: 4_194_304, linesProcessed: 5000, done: false }),
    )
    expect(screen.queryByRole('button', { name: /导出 MD/ })).not.toBeInTheDocument()
  })

  it('clears stale report, drops late result, and aborts stale export on same-path reopen (fileVersion bump) and A -> B switch', async () => {
    let resolveSavePath!: (target: string | null) => void
    const savePathPromise = new Promise<string | null>((resolve) => {
      resolveSavePath = resolve
    })
    let resolveLateV1!: (value: FileInspectReport) => void
    const lateV1Promise = new Promise<FileInspectReport>((resolve) => {
      resolveLateV1 = resolve
    })
    mocks.inspectFile
      .mockResolvedValueOnce(reportFixture({ fileName: 'a.csv', sha256: 'a'.repeat(64) }))
      .mockReturnValueOnce(lateV1Promise)
      .mockResolvedValueOnce(reportFixture({ fileName: 'b.csv', sha256: 'b'.repeat(64) }))
    mocks.pickSavePath
      .mockReturnValueOnce(savePathPromise)
      .mockResolvedValueOnce('/tmp/b.csv.inspect.md')
    mocks.writeTextFile.mockResolvedValue(undefined)

    const sniffA = sniffFixture({ fileName: 'a.csv', byteSize: 30_000_000 })
    const { rerenderPanel } = renderInspect({
      filePath: '/tmp/a.csv',
      fileVersion: 1,
      sniff: sniffA,
    })

    // 1. fileVersion=1 正常完成并点击导出 MD（对话框挂起）
    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    await waitFor(() => expect(screen.getByText(`SHA-256: ${'a'.repeat(64)}`)).toBeInTheDocument())
    fireEvent.click(screen.getByRole('button', { name: /导出 MD/ }))
    await waitFor(() => expect(mocks.pickSavePath).toHaveBeenCalledTimes(1))

    // 2. 在导出对话框未返回前发起同路径重开（fileVersion 1 -> 2），旧报告立即清空
    rerenderPanel({ filePath: '/tmp/a.csv', fileVersion: 2, sniff: sniffA })
    expect(screen.queryByText(`SHA-256: ${'a'.repeat(64)}`)).not.toBeInTheDocument()

    // 旧导出对话框迟到返回路径时，绝不能落盘旧报告
    await act(async () => {
      resolveSavePath('/tmp/stale-a.inspect.md')
      await Promise.resolve()
    })
    expect(mocks.writeTextFile).not.toHaveBeenCalled()

    // 3. fileVersion=2 发起扫描期间切换到文件 B：v2 的迟到结果不能覆盖 B，且 B 可正常导出到 B 目标路径
    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(2))
    rerenderPanel({
      filePath: '/tmp/b.csv',
      fileVersion: 3,
      sniff: sniffFixture({ fileName: 'b.csv', byteSize: 30_000_000 }),
    })
    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    await waitFor(() => expect(screen.getByText(`SHA-256: ${'b'.repeat(64)}`)).toBeInTheDocument())

    await act(async () => {
      resolveLateV1(reportFixture({ fileName: 'a.csv', sha256: 'f'.repeat(64) }))
      await Promise.resolve()
    })
    expect(screen.queryByText(`SHA-256: ${'f'.repeat(64)}`)).not.toBeInTheDocument()
    expect(screen.getByText(`SHA-256: ${'b'.repeat(64)}`)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /导出 MD/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    expect(mocks.writeTextFile.mock.calls[0][0]).toBe('/tmp/b.csv.inspect.md')
    expect(mocks.writeTextFile.mock.calls[0][1]).toContain('# OttoK 文件预检报告 — b.csv')
  })

  it('prevents duplicate trigger while busy and drops stale earlier run on rapid re-execution', async () => {
    let resolveRun1!: (value: FileInspectReport) => void
    const run1Promise = new Promise<FileInspectReport>((resolve) => {
      resolveRun1 = resolve
    })
    mocks.inspectFile
      .mockReturnValueOnce(run1Promise)
      .mockResolvedValueOnce(reportFixture({ fileName: 'dup.csv', sha256: '2'.repeat(64) }))

    const sniffDup = sniffFixture({ fileName: 'dup.csv', byteSize: 30_000_000 })
    const { rerenderPanel } = renderInspect({
      filePath: '/tmp/dup.csv',
      fileVersion: 1,
      sniff: sniffDup,
      busy: true,
    })

    // busy=true 时按钮禁用且不会触发重复扫描
    const startBtn = screen.getByRole('button', { name: /开始预检/ })
    expect(startBtn).toBeDisabled()
    fireEvent.click(startBtn)
    expect(mocks.inspectFile).not.toHaveBeenCalled()

    // 解除 busy 后连续触发两次：第 2 次先完成，第 1 次迟到完成不得覆盖第 2 次结果
    rerenderPanel({ busy: false })
    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    fireEvent.click(screen.getByRole('button', { name: /开始预检/ }))
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(2))
    await waitFor(() => expect(screen.getByText(`SHA-256: ${'2'.repeat(64)}`)).toBeInTheDocument())

    await act(async () => {
      resolveRun1(reportFixture({ fileName: 'dup.csv', sha256: '1'.repeat(64) }))
      await Promise.resolve()
    })
    expect(screen.queryByText(`SHA-256: ${'1'.repeat(64)}`)).not.toBeInTheDocument()
    expect(screen.getByText(`SHA-256: ${'2'.repeat(64)}`)).toBeInTheDocument()
  })
})
