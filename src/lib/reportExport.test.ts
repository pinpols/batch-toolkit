import { describe, expect, it } from 'vitest'

import {
  formatInspectReportMarkdown,
  formatLogAnalyzeReportMarkdown,
  formatReconcileReportMarkdown,
} from './reportExport'

describe('reportExport', () => {
  it('formats inspect, reconcile, and log analyze reports to markdown', () => {
    const inspectMd = formatInspectReportMarkdown({
      fileName: 'orders.csv',
      byteSize: 2048,
      lineCount: 100,
      blankLines: 0,
      sha256: 'abc123',
      hasUtf8Bom: false,
      lineEnding: 'LF',
      expectedColumns: 5,
      invalidUtf8Lines: 0,
      formatMismatchLines: 1,
      healthy: false,
      elapsedMs: 12,
      throughputMbS: 120.5,
      issues: [{ lineNumber: 42, kind: 'BAD_COL', detail: '期望 5 列，实际 4 列' }],
    })
    expect(inspectMd).toContain('# OttoK 文件预检诊断报告')
    expect(inspectMd).toContain('abc123')
    expect(inspectMd).toContain('| 42 | BAD_COL |')

    const reconcileMd = formatReconcileReportMarkdown({
      leftFile: '/a.csv',
      rightFile: '/b.csv',
      leftRecords: 10,
      rightRecords: 10,
      matchedCount: 9,
      leftOnlyCount: 0,
      rightOnlyCount: 0,
      mismatchCount: 1,
      identical: false,
      keyLimitReached: false,
      elapsedMs: 5,
      exportedPath: null,
      diffs: [
        {
          key: 'ORD-1',
          kind: 'VALUE_MISMATCH',
          leftLine: 2,
          rightLine: 2,
          detail: '金额不一致',
        },
      ],
    })
    expect(reconcileMd).toContain('# OttoK 离线双文件对账报告')
    expect(reconcileMd).toContain('ORD-1')

    const logMd = formatLogAnalyzeReportMarkdown({
      path: '/var/log/app.log',
      fileSizeBytes: 102400,
      totalLines: 500,
      totalEvents: 200,
      errorEvents: 3,
      warnEvents: 1,
      infoEvents: 196,
      debugEvents: 0,
      multilineEvents: 3,
      firstTimestamp: '2026-12-26 02:00:00',
      lastTimestamp: '2026-12-26 02:10:00',
      minuteBuckets: [],
      topErrors: [
        {
          fingerprint: 'NullPointerException: order #',
          count: 3,
          firstSeen: '2026-12-26 02:01:00',
          lastSeen: '2026-12-26 02:09:00',
          sampleLine: 18,
          sampleOffset: 1024,
          sampleSnippet: 'java.lang.NullPointerException',
        },
      ],
      elapsedMs: 25,
    })
    expect(logMd).toContain('# OttoK 运维大日志诊断报告')
    expect(logMd).toContain('NullPointerException: order #')
  })
})
