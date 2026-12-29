import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { LogAnalyzerPanel, type LogAnalyzerPanelProps } from '@/features/log/LogAnalyzerPanel'
import type { LogAnalyzeReport, LogTimeSliceReport, LogTraceExtractReport } from '@/types/ops'

const mocks = vi.hoisted(() => ({
  pickSavePath: vi.fn(),
  writeTextFile: vi.fn(),
  revealInFolder: vi.fn(),
  analyzeLogFile: vi.fn(),
  sliceLogByTime: vi.fn(),
  extractLogTrace: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  createTaskId: (prefix: string) => `${prefix}-test`,
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
  revealInFolder: (...args: unknown[]) => mocks.revealInFolder(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  analyzeLogFile: (...args: unknown[]) => mocks.analyzeLogFile(...args),
  sliceLogByTime: (...args: unknown[]) => mocks.sliceLogByTime(...args),
  extractLogTrace: (...args: unknown[]) => mocks.extractLogTrace(...args),
}))

function baseProps(overrides: Partial<LogAnalyzerPanelProps> = {}): LogAnalyzerPanelProps {
  return {
    filePath: '/var/log/app.log',
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onJumpToLine: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
}

function analyzeReportFixture(): LogAnalyzeReport {
  return {
    path: '/var/log/app.log',
    fileSizeBytes: 102400,
    totalLines: 500,
    totalEvents: 120,
    errorEvents: 8,
    warnEvents: 12,
    infoEvents: 100,
    debugEvents: 0,
    multilineEvents: 8,
    firstTimestamp: '2026-12-26 02:10:00',
    lastTimestamp: '2026-12-26 02:12:59',
    minuteBuckets: [
      {
        minute: '2026-12-26 02:10',
        totalEvents: 60,
        errorCount: 6,
        warnCount: 8,
        infoCount: 46,
        firstErrorLine: 18,
        firstErrorOffset: 1024,
      },
      {
        minute: '2026-12-26 02:11',
        totalEvents: 40,
        errorCount: 2,
        warnCount: 4,
        infoCount: 34,
        firstErrorLine: 320,
        firstErrorOffset: 20480,
      },
      {
        minute: '2026-12-26 02:12',
        totalEvents: 20,
        errorCount: 0,
        warnCount: 0,
        infoCount: 20,
        firstErrorLine: null,
        firstErrorOffset: null,
      },
    ],
    topErrors: [
      {
        fingerprint: 'NullPointerException: order #',
        count: 7,
        firstSeen: '2026-12-26 02:10:03',
        lastSeen: '2026-12-26 02:11:48',
        sampleLine: 18,
        sampleOffset: 1024,
        sampleSnippet: 'java.lang.NullPointerException: order #1024',
      },
      {
        fingerprint: 'SQLTimeoutException: pool exhausted',
        count: 1,
        firstSeen: '2026-12-26 02:11:12',
        lastSeen: '2026-12-26 02:11:12',
        sampleLine: 320,
        sampleOffset: 20480,
        sampleSnippet: 'java.sql.SQLTimeoutException: pool exhausted',
      },
    ],
    elapsedMs: 86,
  }
}

function sliceReportFixture(): LogTimeSliceReport {
  return {
    sourcePath: '/var/log/app.log',
    outputPath: '/mock/out/app.slice.log',
    usedBinarySearch: false,
    startByteOffset: 1024,
    endByteOffset: 18432,
    matchedLines: 512,
    outputBytes: 18432,
    elapsedMs: 420,
  }
}

function traceReportFixture(): LogTraceExtractReport {
  return {
    sourcePath: '/var/log/app.log',
    outputPath: '/mock/out/app.trace.log',
    scannedLines: 500,
    matchedEvents: 3,
    writtenLines: 9,
    elapsedMs: 520,
  }
}

describe('LogAnalyzerPanel (React)', () => {
  const clipboardWrite = vi.fn()

  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
    clipboardWrite.mockReset()
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: clipboardWrite },
      configurable: true,
    })
  })

  it('runs streaming analysis, exports report, expands/copies/jumps errors and prefills slice from bucket', async () => {
    mocks.analyzeLogFile.mockImplementation(
      (
        _taskId: string,
        _path: string,
        _options: unknown,
        onProgress?: (progress: unknown) => void,
      ) => {
        onProgress?.({
          bytesProcessed: 102400,
          totalBytes: 102400,
          linesProcessed: 500,
          throughputMbS: 9.5,
          done: true,
        })
        return Promise.resolve(analyzeReportFixture())
      },
    )
    mocks.pickSavePath.mockResolvedValue('/mock/out/app.log_report.md')
    mocks.writeTextFile.mockResolvedValue(undefined)
    clipboardWrite.mockResolvedValue(undefined)
    const props = baseProps()
    render(<LogAnalyzerPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /开始单遍流式诊断/ }))
    await waitFor(() => expect(mocks.analyzeLogFile).toHaveBeenCalledTimes(1))
    expect(mocks.analyzeLogFile.mock.calls[0][0]).toBe('log_analyze-test')
    expect(mocks.analyzeLogFile.mock.calls[0][1]).toBe('/var/log/app.log')
    expect(mocks.analyzeLogFile.mock.calls[0][2]).toEqual({ topN: 20, maxBuckets: 1440 })
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'log_analyze-test',
      '正在流式扫描大日志与聚合异常栈…',
      '/var/log/app.log',
    )
    expect(props.onTaskProgress).toHaveBeenCalledWith(
      'log_analyze-test',
      expect.objectContaining({ bytesProcessed: 102400, done: true }),
    )
    await waitFor(() =>
      expect(props.onNotify).toHaveBeenCalledWith(
        'info',
        '日志诊断完成：120 条事件，ERROR 8，异常指纹 2 类',
      ),
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('log_analyze-test', {
      status: 'success',
      summary: '日志诊断完成：120 条事件，ERROR 8，异常指纹 2 类',
    })
    expect(screen.getByText('NullPointerException: order #')).toBeInTheDocument()
    expect(screen.getByText('行 #18')).toBeInTheDocument()

    fireEvent.click(screen.getAllByLabelText('复制堆栈样例')[0])
    await waitFor(() => expect(props.onNotify).toHaveBeenCalledWith('info', '已复制异常堆栈样例'))
    expect(clipboardWrite).toHaveBeenCalledWith('java.lang.NullPointerException: order #1024')

    fireEvent.click(screen.getByRole('button', { name: 'NullPointerException: order #' }))
    expect(screen.getByText('java.lang.NullPointerException: order #1024')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'NullPointerException: order #' }))
    expect(
      screen.queryByText('java.lang.NullPointerException: order #1024'),
    ).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '行 #18' }))
    expect(props.onJumpToLine).toHaveBeenCalledWith(18)

    fireEvent.click(screen.getByRole('button', { name: /导出报告 \(\.md\)/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    const [reportTarget, reportContent] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(reportTarget).toBe('/mock/out/app.log_report.md')
    expect(reportContent).toContain('# OttoK 运维大日志诊断报告')
    expect(reportContent).toContain('NullPointerException: order #')
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '已导出大日志诊断报告：/mock/out/app.log_report.md',
    )

    fireEvent.click(screen.getByRole('button', { name: /2026-12-26 02:10/ }))
    expect(screen.getByRole('tab', { name: '时间窗二分切片' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(screen.getByPlaceholderText('例如 2026-12-26 02:10:00')).toHaveValue(
      '2026-12-26 02:10:00',
    )
    expect(screen.getByPlaceholderText('例如 2026-12-26 02:15:59')).toHaveValue(
      '2026-12-26 02:10:59',
    )
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '已预填时间窗 2026-12-26 02:10:00 ~ 2026-12-26 02:10:59',
    )
  })

  it('validates, executes and reveals time slices and trace extraction', async () => {
    mocks.pickSavePath
      .mockResolvedValueOnce('/mock/out/app.slice.log')
      .mockResolvedValueOnce('/mock/out/app.trace.log')
    mocks.sliceLogByTime.mockResolvedValue(sliceReportFixture())
    mocks.extractLogTrace.mockResolvedValue(traceReportFixture())
    mocks.revealInFolder.mockResolvedValue(undefined)
    const props = baseProps()
    render(<LogAnalyzerPanel {...props} />)

    fireEvent.click(screen.getByRole('tab', { name: '时间窗二分切片' }))
    fireEvent.click(screen.getByRole('button', { name: /导出切片/ }))
    expect(props.onNotify).toHaveBeenCalledWith(
      'error',
      '请填写起始与结束时间（例如 2026-12-26 02:10:00）',
    )
    expect(mocks.pickSavePath).not.toHaveBeenCalled()

    fireEvent.change(screen.getByPlaceholderText('例如 2026-12-26 02:10:00'), {
      target: { value: '2026-12-26 02:10:00' },
    })
    fireEvent.change(screen.getByPlaceholderText('例如 2026-12-26 02:15:59'), {
      target: { value: '2026-12-26 02:15:59' },
    })
    fireEvent.click(screen.getByLabelText('日志非严格时间有序时强制顺序扫描'))
    fireEvent.click(screen.getByRole('button', { name: /导出切片/ }))
    await waitFor(() => expect(mocks.sliceLogByTime).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('/var/log/app.slice.log')
    expect(mocks.sliceLogByTime.mock.calls[0][0]).toBe('log_slice-test')
    expect(mocks.sliceLogByTime.mock.calls[0][1]).toBe('/var/log/app.log')
    expect(mocks.sliceLogByTime.mock.calls[0][2]).toBe('/mock/out/app.slice.log')
    expect(mocks.sliceLogByTime.mock.calls[0][3]).toEqual({
      startTime: '2026-12-26 02:10:00',
      endTime: '2026-12-26 02:15:59',
      forceLinear: true,
    })
    await waitFor(() =>
      expect(props.onNotify).toHaveBeenCalledWith(
        'info',
        '切片完成（顺序扫描）：导出 512 行（18.00 KB），耗时 420ms',
      ),
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('log_slice-test', {
      status: 'success',
      summary: '切片完成（顺序扫描）：导出 512 行（18.00 KB），耗时 420ms',
      outputPath: '/mock/out/app.slice.log',
    })
    fireEvent.click(screen.getByRole('button', { name: '定位文件' }))
    expect(mocks.revealInFolder).toHaveBeenCalledWith('/mock/out/app.slice.log')

    fireEvent.click(screen.getByRole('tab', { name: 'TraceId 链路抽丝' }))
    fireEvent.click(screen.getByRole('button', { name: /导出链路日志/ }))
    expect(props.onNotify).toHaveBeenCalledWith(
      'error',
      '请输入至少一个 traceId / 关键词，或勾选目标日志级别',
    )

    fireEvent.change(
      screen.getByPlaceholderText('例如 traceId=9f8a12, jobInstance=1024, worker-3'),
      { target: { value: 'traceId=9f8a12，jobInstance=1024,worker-3' } },
    )
    fireEvent.click(screen.getByRole('button', { name: 'ERROR' }))
    fireEvent.click(screen.getByRole('button', { name: 'WARN' }))
    fireEvent.click(screen.getByLabelText('忽略大小写'))
    fireEvent.change(screen.getByPlaceholderText('0 = 不限'), { target: { value: '100' } })
    fireEvent.click(screen.getByRole('button', { name: /导出链路日志/ }))
    await waitFor(() => expect(mocks.extractLogTrace).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenLastCalledWith('/var/log/app.trace.log')
    expect(mocks.extractLogTrace.mock.calls[0][0]).toBe('log_trace-test')
    expect(mocks.extractLogTrace.mock.calls[0][2]).toBe('/mock/out/app.trace.log')
    expect(mocks.extractLogTrace.mock.calls[0][3]).toEqual({
      keywords: ['traceId=9f8a12', 'jobInstance=1024', 'worker-3'],
      ignoreCase: true,
      levels: ['ERROR', 'WARN'],
      maxEvents: 100,
    })
    await waitFor(() =>
      expect(props.onNotify).toHaveBeenCalledWith(
        'info',
        '提取完成：命中 3 条多行事件（9 行），耗时 520ms',
      ),
    )
    expect(screen.getByText('命中 3 条事件（9 行）')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '定位文件' }))
    expect(mocks.revealInFolder).toHaveBeenLastCalledWith('/mock/out/app.trace.log')
  })

  it('discards late analysis responses from the previous file after switching files', async () => {
    let resolveOld!: (value: LogAnalyzeReport) => void
    const oldPromise = new Promise<LogAnalyzeReport>((resolve) => {
      resolveOld = resolve
    })
    mocks.analyzeLogFile.mockReturnValueOnce(oldPromise)
    const props = baseProps()
    const { rerender } = render(<LogAnalyzerPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /开始单遍流式诊断/ }))
    await waitFor(() => expect(mocks.analyzeLogFile).toHaveBeenCalledTimes(1))
    props.filePath = '/var/log/new.log'
    rerender(<LogAnalyzerPanel {...props} />)

    await act(async () => {
      resolveOld({
        ...analyzeReportFixture(),
        path: '/var/log/app.log',
        topErrors: [
          {
            ...analyzeReportFixture().topErrors[0],
            fingerprint: 'OLD FILE ERROR',
          },
        ],
      })
      await Promise.resolve()
    })
    expect(screen.queryByText('OLD FILE ERROR')).not.toBeInTheDocument()
    expect(props.onNotify).not.toHaveBeenCalledWith('info', expect.stringContaining('日志诊断完成'))
    expect(props.onTaskEnd).toHaveBeenCalledWith('log_analyze-test', {
      status: 'success',
      summary: '日志诊断完成：120 条事件，ERROR 8，异常指纹 1 类',
    })
  })

  it('discards late analysis and aborts report export after A -> B -> A round-trip', async () => {
    let resolveSave!: (value: string | null) => void
    const savePromise = new Promise<string | null>((resolve) => {
      resolveSave = resolve
    })
    let resolveLate!: (value: LogAnalyzeReport) => void
    const latePromise = new Promise<LogAnalyzeReport>((resolve) => {
      resolveLate = resolve
    })
    mocks.analyzeLogFile
      .mockResolvedValueOnce(analyzeReportFixture())
      .mockReturnValueOnce(latePromise)
    mocks.pickSavePath.mockReturnValueOnce(savePromise)

    const props = baseProps({ filePath: '/var/log/a.log' })
    const { rerender } = render(<LogAnalyzerPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /开始单遍流式诊断/ }))
    await waitFor(() =>
      expect(screen.getByText('NullPointerException: order #')).toBeInTheDocument(),
    )

    // 打开导出弹窗期间 A -> B -> A，不得写出已作废的旧报告
    fireEvent.click(screen.getByRole('button', { name: /导出报告 \(\.md\)/ }))
    rerender(<LogAnalyzerPanel {...props} filePath="/var/log/b.log" />)
    rerender(<LogAnalyzerPanel {...props} filePath="/var/log/a.log" />)
    await act(async () => {
      resolveSave('/tmp/stale-log-report.md')
      await Promise.resolve()
    })
    expect(mocks.writeTextFile).not.toHaveBeenCalled()

    // 在 A 上发起诊断期间 A -> B -> A，迟到诊断结果必须丢弃
    fireEvent.click(screen.getByRole('button', { name: /开始单遍流式诊断/ }))
    await waitFor(() => expect(mocks.analyzeLogFile).toHaveBeenCalledTimes(2))
    rerender(<LogAnalyzerPanel {...props} filePath="/var/log/b.log" />)
    rerender(<LogAnalyzerPanel {...props} filePath="/var/log/a.log" />)

    await act(async () => {
      resolveLate({
        ...analyzeReportFixture(),
        topErrors: [
          {
            ...analyzeReportFixture().topErrors[0],
            fingerprint: 'LATE_ROUNDTRIP_A_ERROR',
          },
        ],
      })
      await Promise.resolve()
    })
    expect(screen.queryByText('LATE_ROUNDTRIP_A_ERROR')).not.toBeInTheDocument()
  })

  it('clears previous log report immediately when re-running analysis fails on the same file', async () => {
    mocks.analyzeLogFile
      .mockResolvedValueOnce(analyzeReportFixture())
      .mockRejectedValueOnce(new Error('日志文件不可读'))

    const props = baseProps({ filePath: '/var/log/a.log' })
    render(<LogAnalyzerPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /开始单遍流式诊断/ }))
    await waitFor(() =>
      expect(screen.getByText('NullPointerException: order #')).toBeInTheDocument(),
    )

    fireEvent.click(screen.getByRole('button', { name: /开始单遍流式诊断/ }))
    await waitFor(() => expect(mocks.analyzeLogFile).toHaveBeenCalledTimes(2))
    expect(screen.queryByText('NullPointerException: order #')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /导出报告 \(\.md\)/ })).not.toBeInTheDocument()
  })
})
