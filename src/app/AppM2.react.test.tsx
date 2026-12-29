import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/app/App'
import { resetRightDrawerStateForTest } from '@/hooks/useRightDrawer'
import { useTaskQueueStore } from '@/stores/taskQueue'
import type {
  ChkManifest,
  ChkVerifyResult,
  FileInspectReport,
  FilePreview,
  FileSniffResult,
  TaskHistoryRecord,
} from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  pickLocalFile: vi.fn(),
  sniffFile: vi.fn(),
  inspectFile: vi.fn(),
  previewLines: vi.fn(),
  previewTail: vi.fn(),
  pickSavePath: vi.fn(),
  writeTextFile: vi.fn(),
  generateChk: vi.fn(),
  verifyChk: vi.fn(),
}))

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/ipc')>()
  return {
    ...actual,
    pickLocalFile: (...args: unknown[]) => mocks.pickLocalFile(...args),
    sniffFile: (...args: unknown[]) => mocks.sniffFile(...args),
    inspectFile: (...args: unknown[]) => mocks.inspectFile(...args),
    previewLines: (...args: unknown[]) => mocks.previewLines(...args),
    previewTail: (...args: unknown[]) => mocks.previewTail(...args),
    pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
    writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
    generateChk: (...args: unknown[]) => mocks.generateChk(...args),
    verifyChk: (...args: unknown[]) => mocks.verifyChk(...args),
  }
})

function inspectReport(): FileInspectReport {
  return {
    fileName: 'orders-2026-12.csv',
    byteSize: 2_400_000,
    lineCount: 120_000,
    blankLines: 0,
    sha256: 'a'.repeat(64),
    hasUtf8Bom: false,
    lineEnding: 'LF',
    invalidUtf8Lines: 0,
    formatMismatchLines: 1,
    expectedColumns: 5,
    elapsedMs: 1800,
    throughputMbS: 18.6,
    issues: [
      {
        lineNumber: 4,
        kind: 'COLUMN_COUNT_MISMATCH',
        detail: '模拟异常行：第 4 行期望 5 列，实际 3 列',
      },
    ],
    healthy: false,
  }
}

function previewFixture(): FilePreview {
  return {
    fileName: 'orders-2026-12.csv',
    startLine: 1,
    lines: [
      'id,name,phone,amount,city',
      '1,北京,13800000001,1.25,北京',
      '2,上海,13800000002,2.50,上海',
      '4,bad-row,oops',
    ],
    hasMore: true,
  }
}

function manifestFixture(): ChkManifest {
  return {
    schemaVersion: 'file-sidecar-manifest-v1',
    fileName: 'orders-2026-12.csv',
    sizeBytes: 2_400_000,
    checksumType: 'SHA-256',
    checksumValue: 'a'.repeat(64),
    checksumScope: 'RAW_OBJECT',
    recordCount: 120_000,
  }
}

function sniffFixture(path: string, overrides: Partial<FileSniffResult> = {}): FileSniffResult {
  return {
    fileName: path.split('/').pop() || path,
    byteSize: 2_400_000,
    isChkFile: false,
    pairedChkPath: null,
    pairedDataPath: null,
    hasUtf8Bom: false,
    lineEnding: 'LF',
    suggestedDelimiter: ',',
    suggestedFixedByteWidth: null,
    estimatedColumns: 5,
    sampleLines: 10,
    ...overrides,
  }
}

describe('App M2 end-to-end chain (React)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.style.colorScheme = ''
    resetRightDrawerStateForTest()
    useTaskQueueStore.getState().reset()
    Object.values(mocks).forEach((mock) => mock.mockReset())
    mocks.pickLocalFile.mockResolvedValue('/mock/orders-2026-12.csv')
    mocks.sniffFile.mockImplementation((path: string) => Promise.resolve(sniffFixture(path)))
    mocks.inspectFile.mockImplementation(
      (
        _taskId: string,
        _path: string,
        _options: unknown,
        onProgress?: (progress: unknown) => void,
      ) => {
        onProgress?.({
          bytesProcessed: 2_400_000,
          totalBytes: 2_400_000,
          linesProcessed: 120_000,
          throughputMbS: 18.6,
          done: true,
        })
        return Promise.resolve(inspectReport())
      },
    )
    mocks.previewLines.mockResolvedValue(previewFixture())
    mocks.pickSavePath.mockImplementation((defaultPath?: string) =>
      Promise.resolve(`/mock/out/${defaultPath ?? 'export.md'}`),
    )
    mocks.writeTextFile.mockResolvedValue(undefined)
    mocks.generateChk.mockResolvedValue(['/mock/orders-2026-12.csv.chk', manifestFixture()])
    const validVerify: ChkVerifyResult = {
      valid: true,
      chkPath: '/mock/orders-2026-12.csv.chk',
      expected: manifestFixture(),
      actual: manifestFixture(),
      mismatches: [],
    }
    mocks.verifyChk.mockResolvedValue(validVerify)
  })

  it('opens file, inspects, exports report, jumps to issue context, then generates and verifies .chk', async () => {
    const { container } = render(<App />)

    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))
    await waitFor(() =>
      expect(window.localStorage.getItem('ottok.recentFiles')).toContain(
        '/mock/orders-2026-12.csv',
      ),
    )
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(1))
    await waitFor(() =>
      expect(screen.getByText('模拟异常行：第 4 行期望 5 列，实际 3 列')).toBeInTheDocument(),
    )

    fireEvent.click(screen.getByRole('button', { name: /导出 MD/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    const [reportTarget, reportContent] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(reportTarget).toContain('orders-2026-12.csv.inspect.md')
    expect(reportContent).toContain('# OttoK 文件预检报告 — orders-2026-12.csv')

    fireEvent.click(screen.getByRole('button', { name: '4' }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('浏览检索')
    await waitFor(() =>
      expect(mocks.previewLines).toHaveBeenCalledWith('/mock/orders-2026-12.csv', 1, 50),
    )
    const highlightRow = await screen.findByText('4,bad-row,oops')
    expect(highlightRow.parentElement?.className).toContain('destructive')

    fireEvent.click(screen.getByRole('button', { name: /清单验签/ }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('清单验签')
    fireEvent.click(screen.getByRole('button', { name: /生成 \.chk/ }))
    await waitFor(() => expect(screen.getByText('已生成的 .chk 清单内容')).toBeInTheDocument())
    expect(mocks.generateChk).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(screen.getByText('校验通过')).toBeInTheDocument())
    expect(mocks.verifyChk).toHaveBeenCalledWith(
      expect.any(String),
      '/mock/orders-2026-12.csv',
      null,
      expect.any(Function),
    )
    expect(container.querySelector('[data-module-panel="explore"]')).toBeTruthy()
  })

  it('ignores slow stale sniffFile response so rapid file switch A -> B keeps B active', async () => {
    let resolveSniffA!: (value: FileSniffResult) => void
    const sniffAPromise = new Promise<FileSniffResult>((resolve) => {
      resolveSniffA = resolve
    })
    mocks.pickLocalFile
      .mockResolvedValueOnce('/mock/slow-a.csv')
      .mockResolvedValueOnce('/mock/fast-b.csv')
    mocks.sniffFile
      .mockReturnValueOnce(sniffAPromise)
      .mockResolvedValueOnce(sniffFixture('/mock/fast-b.csv', { byteSize: 30_000_000 }))

    const { container } = render(<App />)
    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))
    await waitFor(() => expect(mocks.sniffFile).toHaveBeenCalledWith('/mock/slow-a.csv'))

    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))
    await waitFor(() => expect(container.textContent).toContain('fast-b.csv'))

    // 较慢的 A 识别结果迟到：绝不能把当前文件覆盖回 A
    await act(async () => {
      resolveSniffA(sniffFixture('/mock/slow-a.csv', { byteSize: 30_000_000 }))
      await Promise.resolve()
    })
    expect(container.textContent).toContain('fast-b.csv')
    expect(container.textContent).not.toContain('slow-a.csv')
  })

  it('records failed task status as error (never success) in history even after switching files mid-task', async () => {
    let rejectInspectA!: (reason?: unknown) => void
    const inspectAPromise = new Promise<FileInspectReport>((_resolve, reject) => {
      rejectInspectA = reject
    })
    mocks.pickLocalFile.mockResolvedValueOnce('/mock/a.csv').mockResolvedValueOnce('/mock/b.csv')
    mocks.inspectFile.mockReturnValueOnce(inspectAPromise).mockResolvedValueOnce({
      ...inspectReport(),
      fileName: 'b.csv',
      healthy: true,
      issues: [],
      formatMismatchLines: 0,
    })

    const { container } = render(<App />)
    // 打开文件 A，自动启动预检 A
    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(1))
    expect(mocks.inspectFile.mock.calls[0][1]).toBe('/mock/a.csv')

    // 预检 A 仍在运行时通过 ⌘O 切换到文件 B
    fireEvent.keyDown(window, { key: 'o', metaKey: true })
    await waitFor(() => expect(container.textContent).toContain('b.csv'))

    // 文件 A 的预检失败：历史记录必须准确记录 inputPath=/mock/a.csv 且 status='error'（绝不能误记为 success）
    await act(async () => {
      rejectInspectA(new Error('文件 A 读取失败'))
      await Promise.resolve()
    })

    await waitFor(() => {
      const raw = window.localStorage.getItem('ottok.mock.taskHistory')
      const records = raw ? (JSON.parse(raw) as TaskHistoryRecord[]) : []
      const recordA = records.find((r) => r.inputPath === '/mock/a.csv')
      expect(recordA).toBeTruthy()
      expect(recordA?.status).toBe('error')
      expect(recordA?.summary).toContain('文件 A 读取失败')
    })

    // A 结束释放 busy 后，小文件 B 自动补检并正常完成
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(2))
    expect(mocks.inspectFile.mock.calls[1][1]).toBe('/mock/b.csv')
  })

  it('re-sniffs paired data file when opening a .chk manifest so topbar and downstream modules receive real data metadata', async () => {
    mocks.pickLocalFile.mockResolvedValueOnce('/mock/orders.csv.chk')
    mocks.sniffFile
      .mockResolvedValueOnce(
        sniffFixture('/mock/orders.csv.chk', {
          byteSize: 210,
          isChkFile: true,
          suggestedDelimiter: null,
          pairedDataPath: '/mock/orders.csv',
        }),
      )
      .mockResolvedValueOnce(
        sniffFixture('/mock/orders.csv', {
          byteSize: 12_345,
          isChkFile: false,
          suggestedDelimiter: '|',
          pairedChkPath: '/mock/orders.csv.chk',
        }),
      )

    const { container } = render(<App />)
    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))

    await waitFor(() => expect(mocks.sniffFile).toHaveBeenCalledWith('/mock/orders.csv'))
    expect(container.querySelector('[data-module-panel="sidecar"]')).toHaveAttribute(
      'data-active',
      'true',
    )
    // 顶栏应显示关联后的数据文件名，而非 .chk 清单文件名
    expect(container.textContent).toContain('orders.csv')
    expect(container.textContent).not.toContain('orders.csv.chk')
  })

  it('clears manifest sniff metadata and notifies error when paired data file sniff fails after opening a .chk', async () => {
    mocks.pickLocalFile.mockResolvedValueOnce('/mock/orders.csv.chk')
    mocks.sniffFile
      .mockResolvedValueOnce(
        sniffFixture('/mock/orders.csv.chk', {
          byteSize: 210,
          isChkFile: true,
          suggestedDelimiter: null,
          pairedDataPath: '/mock/orders.csv',
        }),
      )
      .mockRejectedValueOnce(new Error('文件无读取权限'))

    const { container } = render(<App />)
    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))

    await waitFor(() => expect(mocks.sniffFile).toHaveBeenCalledWith('/mock/orders.csv'))
    expect(container.querySelector('[data-module-panel="sidecar"]')).toHaveAttribute(
      'data-active',
      'true',
    )
    // 关联数据文件识别失败后，顶栏绝不能残留 .chk 清单名与 210 B 大小
    const header = container.querySelector('header')
    expect(header?.textContent).toContain('/mock/orders.csv')
    expect(header?.textContent).not.toContain('orders.csv.chk')
    expect(header?.textContent).not.toContain('210 B')
    // 也不应误导提示“已自动关联成功”，而应提示关联数据文件读取失败
    expect(container.textContent).not.toContain('已自动关联同目录数据文件：/mock/orders.csv')
    expect(container.textContent).toContain('读取文件元数据失败')
  })

  it('clears jump target line when switching files so initial highlight from file A never leaks into file B', async () => {
    mocks.pickLocalFile.mockResolvedValueOnce('/mock/a.csv').mockResolvedValueOnce('/mock/b.csv')
    mocks.sniffFile
      .mockResolvedValueOnce(sniffFixture('/mock/a.csv', { byteSize: 512 }))
      .mockResolvedValueOnce(sniffFixture('/mock/b.csv', { byteSize: 30_000_000 }))
    mocks.inspectFile.mockResolvedValueOnce({
      ...inspectReport(),
      fileName: 'a.csv',
      issues: [
        {
          lineNumber: 120,
          kind: 'COLUMN_COUNT_MISMATCH',
          detail: '第 120 行期望 6 列，实际 4 列',
          snippet: '120,broken',
        },
      ],
    })
    mocks.previewLines
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        startLine: 115,
        lines: ['115,ok', '116,ok', '117,ok', '118,ok', '119,ok', '120,broken'],
        hasMore: false,
      })
      .mockResolvedValueOnce({
        fileName: 'b.csv',
        startLine: 1,
        lines: ['id,name', '1,file-b-first-row'],
        hasMore: false,
      })

    render(<App />)
    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))
    await waitFor(() => expect(screen.getByRole('button', { name: '120' })).toBeInTheDocument())

    // 首次通过预检异常行跳转挂载 ExplorePanel
    fireEvent.click(screen.getByRole('button', { name: '120' }))
    await waitFor(() => expect(mocks.previewLines).toHaveBeenCalledWith('/mock/a.csv', 115, 50))

    // 切到文件 B 后必须从第 1 行预览，绝不能粘滞到 115/120 行
    fireEvent.keyDown(window, { key: 'o', metaKey: true })
    await waitFor(() => expect(mocks.previewLines).toHaveBeenCalledWith('/mock/b.csv', 1, 50))
    expect(mocks.previewLines).not.toHaveBeenCalledWith('/mock/b.csv', 115, 50)
  })
})
