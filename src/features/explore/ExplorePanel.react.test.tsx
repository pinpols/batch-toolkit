import { StrictMode } from 'react'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { ExplorePanel } from '@/features/explore/ExplorePanel'

const mocks = vi.hoisted(() => ({
  previewLines: vi.fn(),
  previewTail: vi.fn(),
  pickSavePath: vi.fn(),
  searchFile: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  previewLines: (...args: unknown[]) => mocks.previewLines(...args),
  previewTail: (...args: unknown[]) => mocks.previewTail(...args),
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  searchFile: (...args: unknown[]) => mocks.searchFile(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

function renderPanel(overrides: Partial<Parameters<typeof ExplorePanel>[0]> = {}) {
  const props: Parameters<typeof ExplorePanel>[0] = {
    filePath: '/tmp/cities.csv',
    delimiter: ',',
    highlightLine: null,
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
  const result = render(<ExplorePanel {...props} />)
  return { ...result, props }
}

describe('ExplorePanel (React)', () => {
  beforeEach(() => {
    mocks.previewLines.mockReset()
    mocks.previewTail.mockReset()
    mocks.pickSavePath.mockReset()
    mocks.searchFile.mockReset()
  })

  it('separates header row from tbody while preserving physical line numbers', async () => {
    mocks.previewLines.mockResolvedValueOnce({
      fileName: 'cities.csv',
      startLine: 1,
      lines: ['id,city', '1,北京', '2,上海'],
      hasMore: false,
    })

    renderPanel()
    await waitFor(() => expect(screen.getByText('1,北京')).toBeInTheDocument())

    fireEvent.click(screen.getByRole('button', { name: /表格/ }))

    const headerTexts = screen.getAllByRole('columnheader').map((th) => th.textContent ?? '')
    expect(headerTexts.some((text) => text.includes('id'))).toBe(true)
    expect(headerTexts.some((text) => text.includes('city'))).toBe(true)

    const bodyRows = screen.getAllByRole('row').slice(1)
    expect(bodyRows).toHaveLength(2)
    const firstCells = bodyRows[0].querySelectorAll('td')
    const secondCells = bodyRows[1].querySelectorAll('td')
    expect(firstCells[0].textContent).toBe('2')
    expect(firstCells[2].textContent).toBe('北京')
    expect(secondCells[0].textContent).toBe('3')
    expect(secondCells[2].textContent).toBe('上海')
  })

  it('ignores stale async preview response when switching files rapidly', async () => {
    let resolveSlow!: (value: unknown) => void
    const slowPromise = new Promise((resolve) => {
      resolveSlow = resolve
    })
    mocks.previewLines.mockReturnValueOnce(slowPromise).mockResolvedValueOnce({
      fileName: 'new.csv',
      startLine: 1,
      lines: ['NEW_FILE_LINE'],
      hasMore: false,
    })

    const { rerender, props } = renderPanel({ filePath: '/tmp/old.csv' })
    rerender(<ExplorePanel {...props} filePath="/tmp/new.csv" />)
    await waitFor(() => expect(screen.getByText('NEW_FILE_LINE')).toBeInTheDocument())

    await act(async () => {
      resolveSlow({
        fileName: 'old.csv',
        startLine: 1,
        lines: ['STALE_OLD_LINE'],
        hasMore: false,
      })
      await Promise.resolve()
    })

    expect(screen.getByText('NEW_FILE_LINE')).toBeInTheDocument()
    expect(screen.queryByText('STALE_OLD_LINE')).not.toBeInTheDocument()
  })

  it('loads context and highlights the target line when highlightLine changes', async () => {
    mocks.previewLines.mockResolvedValueOnce({
      fileName: 'cities.csv',
      startLine: 1,
      lines: ['id,city', '1,北京', '2,上海', '3,深圳'],
      hasMore: false,
    })
    const { rerender, props } = renderPanel()
    await waitFor(() => expect(screen.getByText('1,北京')).toBeInTheDocument())

    mocks.previewLines.mockResolvedValueOnce({
      fileName: 'cities.csv',
      startLine: 1,
      lines: ['id,city', '1,北京', '2,上海', '3,深圳'],
      hasMore: false,
    })
    rerender(<ExplorePanel {...props} highlightLine={4} />)

    await waitFor(() =>
      expect(mocks.previewLines).toHaveBeenLastCalledWith('/tmp/cities.csv', 1, 50),
    )
    await waitFor(() => {
      const targetLine = screen.getByText('3,深圳')
      expect(targetLine.parentElement?.className).toContain('destructive')
    })
  })

  it('runs streaming search, notifies, and supports exporting matches', async () => {
    mocks.previewLines.mockResolvedValue({
      fileName: 'cities.csv',
      startLine: 1,
      lines: ['id,city', '1,北京'],
      hasMore: false,
    })
    mocks.pickSavePath.mockResolvedValue('/tmp/search-matches.txt')
    mocks.searchFile.mockResolvedValue({
      fileName: 'cities.csv',
      scannedLines: 2,
      totalMatches: 1,
      elapsedMs: 12,
      exportedPath: '/tmp/search-matches.txt',
      matches: [{ lineNumber: 2, byteOffset: 10, preview: '1,北京' }],
    })
    const onTaskStart = vi.fn()
    const onTaskProgress = vi.fn()
    const onTaskEnd = vi.fn()
    const onNotify = vi.fn()
    renderPanel({ onTaskStart, onTaskProgress, onTaskEnd, onNotify })
    await waitFor(() => expect(screen.getByText('1,北京')).toBeInTheDocument())

    fireEvent.change(screen.getByPlaceholderText('输入订单号 / 卡号 / 关键字'), {
      target: { value: '北京' },
    })
    fireEvent.click(screen.getByRole('button', { name: /搜索导出/ }))

    await waitFor(() => expect(mocks.searchFile).toHaveBeenCalledTimes(1))
    await waitFor(() =>
      expect(onNotify).toHaveBeenCalledWith('info', expect.stringContaining('命中 1 行')),
    )
    expect(onTaskStart).toHaveBeenCalledWith(
      'search-test',
      '正在流式检索大文件…',
      '/tmp/cities.csv',
    )
    expect(onTaskEnd).toHaveBeenCalledWith('search-test', {
      status: 'success',
      summary: expect.stringContaining('命中 1 行'),
      outputPath: '/tmp/search-matches.txt',
    })
    expect(mocks.searchFile.mock.calls[0][2]).toEqual({
      query: '北京',
      caseSensitive: false,
      columnIndex: null,
      delimiter: ',',
      csvQuoted: true,
      maxMatches: 100,
      exportPath: '/tmp/search-matches.txt',
    })
    expect(screen.getByText('#2')).toBeInTheDocument()
  })

  it('clears preview and search report when filePath is cleared or switched, and supports repeated jump to same line', async () => {
    mocks.previewLines.mockResolvedValue({
      fileName: 'a.csv',
      startLine: 1,
      lines: ['id,city', '1,北京', '2,上海'],
      hasMore: false,
    })
    mocks.searchFile.mockResolvedValue({
      fileName: 'a.csv',
      scannedLines: 3,
      totalMatches: 1,
      elapsedMs: 5,
      exportedPath: null,
      matches: [{ lineNumber: 2, byteOffset: 8, preview: '1,北京' }],
    })

    const { rerender, props } = renderPanel({
      filePath: '/tmp/a.csv',
      highlightLine: 2,
      highlightSeq: 1,
    })
    await waitFor(() => expect(screen.getByText('1,北京')).toBeInTheDocument())

    // 执行搜索产生命中列表
    fireEvent.change(screen.getByPlaceholderText('输入订单号 / 卡号 / 关键字'), {
      target: { value: '北京' },
    })
    fireEvent.click(screen.getByRole('button', { name: /^搜索$/ }))
    await waitFor(() => expect(screen.getByText('#2')).toBeInTheDocument())

    // 同行号递增 highlightSeq 时仍应重新触发定位加载
    const callsBeforeRepeatJump = mocks.previewLines.mock.calls.length
    rerender(<ExplorePanel {...props} filePath="/tmp/a.csv" highlightLine={2} highlightSeq={2} />)
    await waitFor(() =>
      expect(mocks.previewLines.mock.calls.length).toBeGreaterThan(callsBeforeRepeatJump),
    )

    // 切换文件时必须清空上一文件的搜索结果
    mocks.previewLines.mockResolvedValueOnce({
      fileName: 'b.csv',
      startLine: 1,
      lines: ['id,city', '9,广州'],
      hasMore: false,
    })
    rerender(
      <ExplorePanel {...props} filePath="/tmp/b.csv" highlightLine={null} highlightSeq={2} />,
    )
    await waitFor(() => expect(screen.getByText('9,广州')).toBeInTheDocument())
    expect(screen.queryByText('#2')).not.toBeInTheDocument()

    // 清空文件时必须清空旧预览内容
    rerender(<ExplorePanel {...props} filePath="" highlightLine={null} highlightSeq={2} />)
    await waitFor(() => expect(screen.queryByText('9,广州')).not.toBeInTheDocument())
  })

  it('clears previous file preview immediately when switching to a file whose preview fails', async () => {
    mocks.previewLines
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        startLine: 1,
        lines: ['id,city', '1,FILE_A_CONTENT'],
        hasMore: false,
      })
      .mockRejectedValueOnce(new Error('文件 B 读取失败'))

    const onNotify = vi.fn()
    const { rerender, props } = renderPanel({ filePath: '/tmp/a.csv', onNotify })
    await waitFor(() => expect(screen.getByText('1,FILE_A_CONTENT')).toBeInTheDocument())

    // 切换到文件 B，B 读取失败：正文绝不能残留文件 A 的内容
    rerender(<ExplorePanel {...props} filePath="/tmp/b.csv" onNotify={onNotify} />)
    expect(screen.queryByText('1,FILE_A_CONTENT')).not.toBeInTheDocument()
    await waitFor(() => expect(onNotify).toHaveBeenCalledWith('error', 'Error: 文件 B 读取失败'))
    expect(screen.queryByText('1,FILE_A_CONTENT')).not.toBeInTheDocument()
  })

  it('loads preview and initial highlight line reliably under React StrictMode double mount', async () => {
    mocks.previewLines.mockResolvedValue({
      fileName: 'strict.csv',
      startLine: 1,
      lines: ['id,city', '1,北京', '2,上海', '3,深圳'],
      hasMore: false,
    })

    const props: Parameters<typeof ExplorePanel>[0] = {
      filePath: '/tmp/strict.csv',
      delimiter: ',',
      highlightLine: 4,
      highlightSeq: 1,
      busy: false,
      onTaskStart: vi.fn(),
      onTaskProgress: vi.fn(),
      onTaskEnd: vi.fn(),
      onNotify: vi.fn(),
    }

    render(
      <StrictMode>
        <ExplorePanel {...props} />
      </StrictMode>,
    )

    // StrictMode 双重挂载后预览不得空白，且初始高亮行正常高亮
    await waitFor(() => expect(screen.getByText('3,深圳')).toBeInTheDocument())
    expect(screen.getByText('3,深圳').parentElement?.className).toContain('destructive')
  })

  it('does not leak initial highlight line from file A into subsequent file B after switching files', async () => {
    mocks.previewLines
      .mockResolvedValue({
        fileName: 'a.csv',
        startLine: 115,
        lines: ['115,a', '116,a', '117,a', '118,a', '119,a', '120,bad'],
        hasMore: false,
      })
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        startLine: 115,
        lines: ['115,a', '116,a', '117,a', '118,a', '119,a', '120,bad'],
        hasMore: false,
      })

    const props: Parameters<typeof ExplorePanel>[0] = {
      filePath: '/tmp/a.csv',
      delimiter: ',',
      highlightLine: 120,
      highlightSeq: 1,
      busy: false,
      onTaskStart: vi.fn(),
      onTaskProgress: vi.fn(),
      onTaskEnd: vi.fn(),
      onNotify: vi.fn(),
    }

    const { rerender } = render(
      <StrictMode>
        <ExplorePanel {...props} />
      </StrictMode>,
    )
    await waitFor(() => expect(mocks.previewLines).toHaveBeenCalledWith('/tmp/a.csv', 115, 50))

    mocks.previewLines.mockClear()
    mocks.previewLines.mockResolvedValue({
      fileName: 'b.csv',
      startLine: 1,
      lines: ['id,name', '1,clean-b'],
      hasMore: false,
    })

    // 即使外部未清空 highlightLine，切到新文件 B 也绝不能粘滞跳转到 115 行
    rerender(
      <StrictMode>
        <ExplorePanel {...props} filePath="/tmp/b.csv" />
      </StrictMode>,
    )
    await waitFor(() => expect(mocks.previewLines).toHaveBeenCalledWith('/tmp/b.csv', 1, 50))
    expect(mocks.previewLines).not.toHaveBeenCalledWith('/tmp/b.csv', 115, 50)
  })

  it('discards late search results from first file A after A -> B -> A round-trip', async () => {
    let resolveFirstSearch!: (value: unknown) => void
    const firstSearchPromise = new Promise((resolve) => {
      resolveFirstSearch = resolve
    })
    mocks.previewLines.mockResolvedValue({
      fileName: 'a.csv',
      startLine: 1,
      lines: ['id,city', '1,北京'],
      hasMore: false,
    })
    mocks.searchFile.mockReturnValueOnce(firstSearchPromise)

    const { rerender, props } = renderPanel({ filePath: '/tmp/a.csv' })
    await waitFor(() => expect(screen.getByText('1,北京')).toBeInTheDocument())

    // 1. 在文件 A 上发起搜索
    fireEvent.change(screen.getByPlaceholderText('输入订单号 / 卡号 / 关键字'), {
      target: { value: '北京' },
    })
    fireEvent.click(screen.getByRole('button', { name: /^搜索$/ }))
    await waitFor(() => expect(mocks.searchFile).toHaveBeenCalledTimes(1))

    // 2. 切换至文件 B，再重新切回文件 A
    rerender(<ExplorePanel {...props} filePath="/tmp/b.csv" />)
    rerender(<ExplorePanel {...props} filePath="/tmp/a.csv" />)

    // 3. 第一次打开 A 的搜索结果迟到：必须被丢弃，不能回写旧命中或弹通知
    await act(async () => {
      resolveFirstSearch({
        fileName: 'a.csv',
        scannedLines: 2,
        totalMatches: 1,
        elapsedMs: 10,
        exportedPath: null,
        matches: [{ lineNumber: 2, byteOffset: 8, preview: 'STALE_SEARCH_HIT_FROM_FIRST_A' }],
      })
      await Promise.resolve()
    })

    expect(screen.queryByText('STALE_SEARCH_HIT_FROM_FIRST_A')).not.toBeInTheDocument()
    expect(props.onNotify).not.toHaveBeenCalledWith('info', expect.stringContaining('检索完成'))
  })

  it('aborts search-export after A -> B -> A round-trip while save dialog is open', async () => {
    let resolveSave!: (value: string | null) => void
    const savePromise = new Promise<string | null>((resolve) => {
      resolveSave = resolve
    })
    mocks.previewLines.mockResolvedValue({
      fileName: 'a.csv',
      startLine: 1,
      lines: ['id,city', '1,北京'],
      hasMore: false,
    })
    mocks.pickSavePath.mockReturnValueOnce(savePromise)

    const { rerender, props } = renderPanel({ filePath: '/tmp/a.csv' })
    await waitFor(() => expect(screen.getByText('1,北京')).toBeInTheDocument())

    fireEvent.change(screen.getByPlaceholderText('输入订单号 / 卡号 / 关键字'), {
      target: { value: '北京' },
    })
    fireEvent.click(screen.getByRole('button', { name: /搜索导出/ }))
    await waitFor(() => expect(mocks.pickSavePath).toHaveBeenCalledTimes(1))

    rerender(<ExplorePanel {...props} filePath="/tmp/b.csv" />)
    rerender(<ExplorePanel {...props} filePath="/tmp/a.csv" />)

    await act(async () => {
      resolveSave('/tmp/stale-export.txt')
      await Promise.resolve()
    })

    expect(mocks.searchFile).not.toHaveBeenCalled()
  })

  it('clears previous search report immediately when re-running search fails on the same file', async () => {
    mocks.previewLines.mockResolvedValue({
      fileName: 'a.csv',
      startLine: 1,
      lines: ['id,city', '1,北京'],
      hasMore: false,
    })
    mocks.searchFile
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        scannedLines: 2,
        totalMatches: 1,
        elapsedMs: 5,
        exportedPath: null,
        matches: [{ lineNumber: 2, byteOffset: 8, preview: 'FIRST_SEARCH_HIT' }],
      })
      .mockRejectedValueOnce(new Error('文件读取失败'))

    renderPanel({ filePath: '/tmp/a.csv' })
    await waitFor(() => expect(screen.getByText('1,北京')).toBeInTheDocument())

    fireEvent.change(screen.getByPlaceholderText('输入订单号 / 卡号 / 关键字'), {
      target: { value: '北京' },
    })
    fireEvent.click(screen.getByRole('button', { name: /^搜索$/ }))
    await waitFor(() => expect(screen.getByText('FIRST_SEARCH_HIT')).toBeInTheDocument())

    fireEvent.click(screen.getByRole('button', { name: /^搜索$/ }))
    await waitFor(() => expect(mocks.searchFile).toHaveBeenCalledTimes(2))
    expect(screen.queryByText('FIRST_SEARCH_HIT')).not.toBeInTheDocument()
  })
})
