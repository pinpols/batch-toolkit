import { describe, expect, it } from 'vitest'

import {
  buildInspectMarkdownReport,
  calcProgressPercent,
  deriveSiblingPath,
  formatBytes,
  formatDuration,
  parseDelimitedRow,
} from './format'

describe('format helpers', () => {
  it('formats byte sizes and durations cleanly', () => {
    expect(formatBytes(512)).toBe('512 B')
    expect(formatBytes(1536)).toBe('1.50 KB')
    expect(formatBytes(10 * 1024 * 1024)).toBe('10.00 MB')
    expect(formatDuration(240)).toBe('240 ms')
    expect(formatDuration(1520)).toBe('1.52 s')
    expect(calcProgressPercent(50, 200)).toBe(25)
    expect(calcProgressPercent(10, 0)).toBe(0)
  })

  it('parses RFC 4180 quoted CSV fields accurately', () => {
    expect(parseDelimitedRow('1,"alice, jr","say ""hi"""', ',', true)).toEqual([
      '1',
      'alice, jr',
      'say "hi"',
    ])
    expect(parseDelimitedRow('a|b|c', '|', false)).toEqual(['a', 'b', 'c'])
  })

  it('derives sibling output paths and builds markdown report', () => {
    expect(deriveSiblingPath('/tmp/orders.csv', 'clean')).toBe('/tmp/orders.clean.csv')
    expect(deriveSiblingPath('/tmp/rawdata', 'bad')).toBe('/tmp/rawdata.bad')

    const md = buildInspectMarkdownReport({
      fileName: 'orders.csv',
      byteSize: 2048,
      lineCount: 10,
      blankLines: 0,
      sha256: 'abc123',
      hasUtf8Bom: false,
      lineEnding: 'LF',
      invalidUtf8Lines: 0,
      formatMismatchLines: 1,
      expectedColumns: 3,
      elapsedMs: 12,
      throughputMbS: 120,
      healthy: false,
      issues: [{ lineNumber: 4, kind: 'COLUMN_COUNT_MISMATCH', detail: '期望 3 列，实际 2 列' }],
    })
    expect(md).toContain('# OttoK 文件预检报告 — orders.csv')
    expect(md).toContain('COLUMN_COUNT_MISMATCH')
  })
})
