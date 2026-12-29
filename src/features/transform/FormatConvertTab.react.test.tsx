import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { FormatConvertTab, type FormatConvertTabProps } from '@/features/transform/FormatConvertTab'
import type { HexDumpReport } from '@/types/ops'

const mocks = vi.hoisted(() => ({
  pickSavePath: vi.fn(),
  revealInFolder: vi.fn(),
  jsonToCsv: vi.fn(),
  csvToJson: vi.fn(),
  convertBinFixed: vi.fn(),
  previewHexDump: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  revealInFolder: (...args: unknown[]) => mocks.revealInFolder(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

vi.mock('@/lib/ipcOps', () => ({
  jsonToCsv: (...args: unknown[]) => mocks.jsonToCsv(...args),
  csvToJson: (...args: unknown[]) => mocks.csvToJson(...args),
  convertBinFixed: (...args: unknown[]) => mocks.convertBinFixed(...args),
  previewHexDump: (...args: unknown[]) => mocks.previewHexDump(...args),
}))

function renderTab(overrides: Partial<FormatConvertTabProps> = {}) {
  const props: FormatConvertTabProps = {
    filePath: '/tmp/orders.csv',
    delimiter: ',',
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
  const result = render(<FormatConvertTab {...props} />)
  return { ...result, props }
}

function hexReportFixture(startOffset: number, fileSizeBytes = 512): HexDumpReport {
  return {
    path: '/tmp/orders.bin',
    fileSizeBytes,
    startOffset,
    bytesRead: 256,
    magicHint: '未识别二进制或定长记录数据',
    rows: [
      {
        offset: startOffset,
        offsetHex: `0x${startOffset.toString(16).padStart(8, '0').toUpperCase()}`,
        hexBytes: '00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F',
        asciiPreview: '................',
      },
    ],
  }
}

describe('FormatConvertTab (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('converts JSON to CSV and CSV to JSON array/JSONL with configured options', async () => {
    mocks.pickSavePath
      .mockResolvedValueOnce('/tmp/orders.from_json.csv.csv')
      .mockResolvedValueOnce('/tmp/orders.from_csv.csv.json')
    mocks.jsonToCsv.mockResolvedValueOnce({
      sourcePath: '/tmp/orders.jsonl',
      outputPath: '/tmp/orders.from_json.csv.csv',
      detectedFormat: 'JSONL',
      columns: ['id', 'name', 'amount'],
      writtenRows: 5000,
      skippedLines: 0,
      elapsedMs: 520,
    })
    mocks.csvToJson.mockResolvedValueOnce({
      sourcePath: '/tmp/orders.csv',
      outputPath: '/tmp/orders.from_csv.json',
      outputFormat: 'JSON_ARRAY',
      writtenRecords: 5000,
      elapsedMs: 450,
    })
    const { props } = renderTab({ delimiter: '|' })

    fireEvent.click(screen.getByLabelText('嵌套对象扁平化'))
    fireEvent.click(screen.getByLabelText('输出表头'))
    fireEvent.click(screen.getByRole('button', { name: /转为 CSV/ }))

    await waitFor(() => expect(mocks.jsonToCsv).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('/tmp/orders.from_json.csv.csv')
    expect(mocks.jsonToCsv.mock.calls[0][0]).toBe('json2csv-test')
    expect(mocks.jsonToCsv.mock.calls[0][1]).toBe('/tmp/orders.csv')
    expect(mocks.jsonToCsv.mock.calls[0][2]).toBe('/tmp/orders.from_json.csv.csv')
    expect(mocks.jsonToCsv.mock.calls[0][3]).toEqual({
      delimiter: '|',
      flattenNested: false,
      writeHeader: false,
      inferRows: 2000,
    })
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '转换完成（JSONL → CSV）：写入 5000 行，3 列',
    )
    expect(screen.getByText('5000 行 · 3 列（定位）')).toBeInTheDocument()

    fireEvent.click(screen.getByLabelText('推断数字/布尔'))
    fireEvent.click(screen.getByLabelText('输出 JSON 数组'))
    fireEvent.click(screen.getByRole('button', { name: /转为 JSON 数组/ }))

    await waitFor(() => expect(mocks.csvToJson).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenLastCalledWith('/tmp/orders.from_csv.csv.json')
    expect(mocks.csvToJson.mock.calls[0][3]).toEqual({
      delimiter: '|',
      csvQuoted: true,
      hasHeader: true,
      outputArray: true,
      inferTypes: false,
    })
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '转换完成（CSV → JSON_ARRAY）：写入 5000 条记录',
    )
    expect(screen.getByText('5000 条（定位）')).toBeInTheDocument()
  })

  it('converts fixed-width binary files and pages through hex preview', async () => {
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/orders.from_bin.csv.bin')
    mocks.convertBinFixed.mockResolvedValueOnce({
      sourcePath: '/tmp/orders.bin',
      outputPath: '/tmp/orders.from_bin.csv',
      recordByteWidth: 40,
      processedRecords: 5000,
      trailingPartialBytes: 5,
      truncatedFields: 0,
      elapsedMs: 480,
    })
    mocks.previewHexDump
      .mockResolvedValueOnce(hexReportFixture(0))
      .mockResolvedValueOnce(hexReportFixture(256))
    const { container, props } = renderTab({ filePath: '/tmp/orders.bin', delimiter: ';' })

    fireEvent.click(screen.getByRole('button', { name: /执行 \.bin 互转/ }))
    await waitFor(() => expect(mocks.convertBinFixed).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('/tmp/orders.from_bin.csv.bin')
    expect(mocks.convertBinFixed.mock.calls[0][3]).toMatchObject({
      direction: 'BIN_TO_DELIMITED',
      delimiter: ';',
      encoding: 'GBK',
      csvQuoted: true,
      hasHeader: true,
      trimPadding: true,
    })
    expect(mocks.convertBinFixed.mock.calls[0][3].fields).toEqual([
      { name: 'acct_no', width: 16, align: 'LEFT', padChar: ' ' },
      { name: 'cust_name', width: 12, align: 'LEFT', padChar: ' ' },
      { name: 'amount', width: 12, align: 'RIGHT', padChar: '0' },
    ])
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '互转完成（每条 40B）：处理 5000 条记录，尾部余留 5B',
    )
    expect(container.textContent).toContain('单条 40B · 处理 5000 条')

    fireEvent.click(screen.getByRole('button', { name: /Hex 预览/ }))
    await waitFor(() => expect(mocks.previewHexDump).toHaveBeenCalledTimes(1))
    expect(mocks.previewHexDump).toHaveBeenCalledWith('/tmp/orders.bin', 0, 256)
    await waitFor(() =>
      expect(container.textContent).toContain('魔数识别：未识别二进制或定长记录数据'),
    )
    expect(screen.getByText('0x00000000')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '+256B' }))
    await waitFor(() => expect(mocks.previewHexDump).toHaveBeenCalledTimes(2))
    expect(mocks.previewHexDump).toHaveBeenLastCalledWith('/tmp/orders.bin', 256, 256)
    expect(await screen.findByText('0x00000100')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: '+256B' })).toBeDisabled()
  })

  it('discards stale hex preview responses when switching files rapidly', async () => {
    let resolveSlow!: (value: HexDumpReport) => void
    const slowPromise = new Promise<HexDumpReport>((resolve) => {
      resolveSlow = resolve
    })
    mocks.previewHexDump.mockReturnValueOnce(slowPromise).mockResolvedValueOnce({
      ...hexReportFixture(0, 128),
      path: '/tmp/new.bin',
      magicHint: 'GZIP 压缩流（1F 8B）',
      rows: [
        {
          offset: 0,
          offsetHex: '0x00000000',
          hexBytes: '1F 8B 08 00',
          asciiPreview: '....',
        },
      ],
    })
    const { rerender, props } = renderTab({ filePath: '/tmp/old.bin' })

    fireEvent.click(screen.getByRole('button', { name: /Hex 预览/ }))
    await waitFor(() => expect(mocks.previewHexDump).toHaveBeenCalledTimes(1))

    rerender(<FormatConvertTab {...props} filePath="/tmp/new.bin" />)
    fireEvent.click(screen.getByRole('button', { name: /Hex 预览/ }))
    await waitFor(() => expect(mocks.previewHexDump).toHaveBeenCalledTimes(2))
    expect(await screen.findByText(/GZIP 压缩流/)).toBeInTheDocument()

    await act(async () => {
      resolveSlow({
        ...hexReportFixture(0),
        path: '/tmp/old.bin',
        magicHint: 'OLD_STALE_MAGIC',
      })
      await Promise.resolve()
    })
    expect(screen.queryByText(/OLD_STALE_MAGIC/)).not.toBeInTheDocument()
  })

  it('clears reports and hex state when switching files', async () => {
    mocks.pickSavePath.mockResolvedValueOnce('/tmp/orders.from_csv.jsonl')
    mocks.csvToJson.mockResolvedValueOnce({
      sourcePath: '/tmp/orders.csv',
      outputPath: '/tmp/orders.from_csv.jsonl',
      outputFormat: 'JSONL',
      writtenRecords: 12,
      elapsedMs: 3,
    })
    const { rerender, props } = renderTab()
    fireEvent.click(screen.getByRole('button', { name: /转为 JSONL/ }))
    expect(await screen.findByText('12 条（定位）')).toBeInTheDocument()

    rerender(<FormatConvertTab {...props} filePath="/tmp/other.csv" />)
    expect(screen.queryByText('12 条（定位）')).not.toBeInTheDocument()
  })
})
