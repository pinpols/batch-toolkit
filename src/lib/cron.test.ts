import { describe, expect, it } from 'vitest'

import { detectWindowOverlaps, evaluateCronExpression } from './cron'

describe('cron offline engine', () => {
  it('evaluates 5-field and 6-field cron expressions', () => {
    const base = new Date('2026-12-25T00:00:00')
    const r5 = evaluateCronExpression('30 2 * * *', 3, base)
    expect(r5.valid).toBe(true)
    expect(r5.nextRuns).toHaveLength(3)
    expect(r5.nextRuns[0]).toBe('2026-12-25 02:30:00')

    const r6 = evaluateCronExpression('15 0/30 1 * * ?', 2, base)
    expect(r6.valid).toBe(true)
    expect(r6.nextRuns[0]).toBe('2026-12-25 01:00:15')
    expect(r6.nextRuns[1]).toBe('2026-12-25 01:30:15')
  })

  it('detects overlapping batch windows including overnight spans', () => {
    const overlaps = detectWindowOverlaps([
      { id: '1', name: '日终清算', start: '23:00', end: '02:00' },
      { id: '2', name: '对账入库', start: '01:30', end: '04:00' },
      { id: '3', name: '报表导出', start: '05:00', end: '06:00' },
    ])
    expect(overlaps).toHaveLength(1)
    expect(overlaps[0].overlapMinutes).toBe(30)
    expect(overlaps[0].rangeText).toBe('01:30 ~ 02:00')
  })
})
