import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { TransformPanel, type TransformPanelProps } from '@/features/transform/TransformPanel'

const mocks = vi.hoisted(() => ({
  pickSavePath: vi.fn(),
  pickLocalDirectory: vi.fn(),
  pickMultipleFiles: vi.fn(),
  revealInFolder: vi.fn(),
  cleanFile: vi.fn(),
  normalizeFile: vi.fn(),
  splitFile: vi.fn(),
  mergeFiles: vi.fn(),
  detectEncoding: vi.fn(),
  transcodeFile: vi.fn(),
  compressGzip: vi.fn(),
  decompressGzip: vi.fn(),
  alignDelimitedFile: vi.fn(),
  checkOrAlignFixedWidth: vi.fn(),
  convertFixedDelimited: vi.fn(),
  splitByColumn: vi.fn(),
  jsonToCsv: vi.fn(),
  csvToJson: vi.fn(),
  convertBinFixed: vi.fn(),
  previewHexDump: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  pickLocalDirectory: (...args: unknown[]) => mocks.pickLocalDirectory(...args),
  pickMultipleFiles: (...args: unknown[]) => mocks.pickMultipleFiles(...args),
  revealInFolder: (...args: unknown[]) => mocks.revealInFolder(...args),
  cleanFile: (...args: unknown[]) => mocks.cleanFile(...args),
  normalizeFile: (...args: unknown[]) => mocks.normalizeFile(...args),
  splitFile: (...args: unknown[]) => mocks.splitFile(...args),
  mergeFiles: (...args: unknown[]) => mocks.mergeFiles(...args),
  detectEncoding: (...args: unknown[]) => mocks.detectEncoding(...args),
  transcodeFile: (...args: unknown[]) => mocks.transcodeFile(...args),
  compressGzip: (...args: unknown[]) => mocks.compressGzip(...args),
  decompressGzip: (...args: unknown[]) => mocks.decompressGzip(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

vi.mock('@/lib/ipcOps', () => ({
  alignDelimitedFile: (...args: unknown[]) => mocks.alignDelimitedFile(...args),
  checkOrAlignFixedWidth: (...args: unknown[]) => mocks.checkOrAlignFixedWidth(...args),
  convertFixedDelimited: (...args: unknown[]) => mocks.convertFixedDelimited(...args),
  splitByColumn: (...args: unknown[]) => mocks.splitByColumn(...args),
  jsonToCsv: (...args: unknown[]) => mocks.jsonToCsv(...args),
  csvToJson: (...args: unknown[]) => mocks.csvToJson(...args),
  convertBinFixed: (...args: unknown[]) => mocks.convertBinFixed(...args),
  previewHexDump: (...args: unknown[]) => mocks.previewHexDump(...args),
}))

function renderPanel(overrides: Partial<TransformPanelProps> = {}) {
  const props: TransformPanelProps = {
    filePath: '/tmp/orders.csv',
    delimiter: ';',
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
  const result = render(<TransformPanel {...props} />)
  return { ...result, props }
}

describe('TransformPanel (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('switches across all four transform tabs and keeps form state alive', () => {
    renderPanel()

    expect(screen.getByRole('heading', { name: '分离正常行与异常行' })).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: '大文件拆分' })).not.toBeInTheDocument()

    fireEvent.click(screen.getByLabelText('去除 UTF-8 BOM'))
    fireEvent.click(screen.getByRole('tab', { name: '拆分与合并' }))
    expect(screen.getByRole('tab', { name: '拆分与合并' })).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('heading', { name: '大文件拆分' })).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: '分离正常行与异常行' })).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('tab', { name: '列对齐与定长' }))
    expect(screen.getByRole('heading', { name: '分隔符列数对齐修复' })).toBeInTheDocument()

    fireEvent.click(screen.getByRole('tab', { name: 'JSON 与 .bin 互转' }))
    expect(screen.getByRole('heading', { name: 'JSON / JSONL ↔ CSV 流式互转' })).toBeInTheDocument()

    fireEvent.click(screen.getByRole('tab', { name: '基础清洗与转码' }))
    expect(screen.getByLabelText('去除 UTF-8 BOM')).not.toBeChecked()
  })

  it('runs clean, normalize, detect encoding, transcode and gzip operations with options', async () => {
    mocks.cleanFile.mockResolvedValueOnce({
      cleanPath: '/tmp/orders.clean.csv',
      badPath: '/tmp/orders.bad.csv',
      totalLines: 100,
      cleanLines: 99,
      badLines: 1,
      elapsedMs: 12,
    })
    mocks.pickSavePath
      .mockResolvedValueOnce('/tmp/orders.normalized.csv')
      .mockResolvedValueOnce('/tmp/orders.utf8.csv')
      .mockResolvedValueOnce('/tmp/orders.csv.gz')
      .mockResolvedValueOnce('/tmp/orders.csv')
    mocks.normalizeFile.mockResolvedValueOnce({
      outputPath: '/tmp/orders.normalized.csv',
      totalLines: 100,
      bytesWritten: 2048,
      strippedBom: false,
      elapsedMs: 4,
    })
    mocks.detectEncoding.mockResolvedValueOnce({
      detected: 'GB18030',
      hasBom: false,
      confidence: '高',
    })
    mocks.transcodeFile.mockResolvedValueOnce({
      inputPath: '/tmp/orders.csv',
      outputPath: '/tmp/orders.utf8.csv',
      detectedEncoding: 'GBK',
      bytesRead: 2048,
      bytesWritten: 1900,
      hadMalformedSequences: false,
      outputSha256: 'a'.repeat(64),
      chkPath: '/tmp/orders.utf8.csv.chk',
      elapsedMs: 5,
    })
    mocks.compressGzip.mockResolvedValueOnce({
      inputPath: '/tmp/orders.csv',
      outputPath: '/tmp/orders.csv.gz',
      inputBytes: 2048,
      outputBytes: 512,
      outputSha256: 'b'.repeat(64),
      chkPath: '/tmp/orders.csv.gz.chk',
      elapsedMs: 3,
    })
    mocks.decompressGzip.mockResolvedValueOnce({
      inputPath: '/tmp/orders.csv',
      outputPath: '/tmp/orders.csv',
      inputBytes: 512,
      outputBytes: 2048,
      outputSha256: 'c'.repeat(64),
      chkPath: null,
      elapsedMs: 3,
    })
    const { props } = renderPanel()

    fireEvent.click(screen.getByRole('button', { name: /开始分离/ }))
    await waitFor(() => expect(mocks.cleanFile).toHaveBeenCalledTimes(1))
    expect(mocks.cleanFile.mock.calls[0][0]).toBe('clean-test')
    expect(mocks.cleanFile.mock.calls[0][1]).toBe('/tmp/orders.csv')
    expect(mocks.cleanFile.mock.calls[0][2]).toBe('/tmp/orders.clean.csv')
    expect(mocks.cleanFile.mock.calls[0][3]).toBe('/tmp/orders.bad.csv')
    expect(mocks.cleanFile.mock.calls[0][4]).toEqual({
      delimiter: ';',
      csvQuoted: true,
      fixedByteWidth: null,
      maxIssues: 50,
      skipHeaderLines: 0,
      skipFooterLines: 0,
    })
    expect(await screen.findByText('合法 99 行')).toBeInTheDocument()
    expect(screen.getByText('坏行 1 行')).toBeInTheDocument()
    expect(props.onNotify).toHaveBeenCalledWith('info', '剥离完成：合法 99 行，异常 1 行')
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'clean-test',
      '正在流式剥离坏行…',
      '/tmp/orders.csv',
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('clean-test', {
      status: 'success',
      summary: '剥离完成：合法 99 行，异常 1 行',
    })

    fireEvent.change(screen.getByDisplayValue('LF (\\n)'), {
      target: { value: 'CRLF' },
    })
    fireEvent.click(screen.getByLabelText('去除 UTF-8 BOM'))
    fireEvent.click(screen.getByRole('button', { name: /执行转换/ }))
    await waitFor(() => expect(mocks.normalizeFile).toHaveBeenCalledTimes(1))
    expect(mocks.normalizeFile.mock.calls[0][2]).toEqual({
      outputPath: '/tmp/orders.normalized.csv',
      targetLineEnding: 'CRLF',
      stripUtf8Bom: false,
    })
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '规范化写出完成：/tmp/orders.normalized.csv',
    )

    fireEvent.click(screen.getByRole('button', { name: '探测编码' }))
    await waitFor(() => expect(mocks.detectEncoding).toHaveBeenCalledWith('/tmp/orders.csv'))
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '字符集探测结果：GB18030（无 BOM，置信度 高）',
    )

    fireEvent.change(screen.getByDisplayValue('自动探测'), {
      target: { value: 'GBK' },
    })
    fireEvent.click(screen.getByRole('button', { name: /执行转码/ }))
    await waitFor(() => expect(mocks.transcodeFile).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('/tmp/orders.utf8.csv')
    expect(mocks.transcodeFile.mock.calls[0][2]).toMatchObject({
      outputPath: '/tmp/orders.utf8.csv',
      sourceEncoding: 'GBK',
      targetLineEnding: 'CRLF',
      stripUtf8Bom: true,
      generateChk: true,
    })
    expect(props.onNotify).toHaveBeenCalledWith('info', '转码完成（GBK → UTF-8，写出 1.86 KB）')

    fireEvent.click(screen.getByRole('button', { name: /压缩/ }))
    await waitFor(() => expect(mocks.compressGzip).toHaveBeenCalledTimes(1))
    expect(mocks.compressGzip.mock.calls[0].slice(1)).toEqual([
      '/tmp/orders.csv',
      '/tmp/orders.csv.gz',
      true,
      expect.any(Function),
    ])
    expect(props.onNotify).toHaveBeenCalledWith('info', '压缩完成：2.00 KB → 512 B')

    fireEvent.click(screen.getByRole('button', { name: '解压' }))
    await waitFor(() => expect(mocks.decompressGzip).toHaveBeenCalledTimes(1))
    expect(mocks.decompressGzip.mock.calls[0].slice(1, 4)).toEqual([
      '/tmp/orders.csv',
      '/tmp/orders.csv',
      true,
    ])
    expect(props.onNotify).toHaveBeenCalledWith('info', '解压完成：512 B → 2.00 KB')
  })

  it('splits by max lines and merges multiple files, warning when fewer than two files are picked', async () => {
    mocks.pickLocalDirectory.mockResolvedValueOnce('/tmp/shards')
    mocks.splitFile.mockResolvedValueOnce({
      sourceFile: '/tmp/orders.csv',
      totalLines: 120000,
      shardCount: 3,
      shards: [],
      elapsedMs: 480,
    })
    mocks.pickMultipleFiles
      .mockResolvedValueOnce(['/tmp/a.csv', '/tmp/b.csv'])
      .mockResolvedValueOnce(['/tmp/only.csv'])
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/merged.csv')
    mocks.mergeFiles.mockResolvedValueOnce({
      outputPath: '/tmp/merged.csv',
      chkPath: '/tmp/merged.csv.chk',
      inputCount: 2,
      totalLines: 239999,
      totalBytes: 4_800_000,
      elapsedMs: 520,
    })
    const { props } = renderPanel()

    fireEvent.click(screen.getByRole('tab', { name: '拆分与合并' }))
    fireEvent.change(screen.getByLabelText('每片行数'), { target: { value: '50000' } })
    fireEvent.click(screen.getByLabelText('保留表头'))
    fireEvent.click(screen.getByRole('button', { name: /开始拆分/ }))
    await waitFor(() => expect(mocks.splitFile).toHaveBeenCalledTimes(1))
    expect(mocks.pickLocalDirectory).toHaveBeenCalledTimes(1)
    expect(mocks.splitFile.mock.calls[0][2]).toEqual({
      outputDir: '/tmp/shards',
      maxLines: 50000,
      maxBytes: null,
      preserveHeader: false,
      generateChk: true,
    })
    expect(props.onNotify).toHaveBeenCalledWith('info', '分片完成：共生成 3 个分片')
    expect(await screen.findByText(/已切分为 3 个分片/)).toBeInTheDocument()

    fireEvent.click(screen.getByLabelText('跳过后续文件表头'))
    fireEvent.click(screen.getByRole('button', { name: /选择合并/ }))
    await waitFor(() => expect(mocks.mergeFiles).toHaveBeenCalledTimes(1))
    expect(mocks.mergeFiles.mock.calls[0][1]).toEqual({
      inputPaths: ['/tmp/a.csv', '/tmp/b.csv'],
      outputPath: '/tmp/merged.csv',
      skipSubsequentHeaders: false,
      generateChk: true,
    })
    expect(props.onNotify).toHaveBeenCalledWith('info', '合并完成：共 239,999 行（4.58 MB）')
    expect(await screen.findByText(/已合并 2 个文件/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /选择合并/ }))
    await waitFor(() =>
      expect(props.onNotify).toHaveBeenCalledWith('error', '请至少选择 2 个要合并的文件'),
    )
    expect(mocks.mergeFiles).toHaveBeenCalledTimes(1)
  })

  it('notifies errors and always ends the task when an operation fails', async () => {
    mocks.cleanFile.mockRejectedValueOnce(new Error('磁盘已满'))
    const { props } = renderPanel()
    fireEvent.click(screen.getByRole('button', { name: /开始分离/ }))
    await waitFor(() => expect(props.onNotify).toHaveBeenCalledWith('error', 'Error: 磁盘已满'))
    expect(props.onTaskEnd).toHaveBeenCalledWith('clean-test', {
      status: 'error',
      summary: '磁盘已满',
    })
  })
})
