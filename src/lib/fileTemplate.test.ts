import { describe, expect, it } from 'vitest'

import type { ColumnProfile, FileProfileReport } from '@/types/toolkit'

import {
  buildBatchConsoleFileTemplate,
  buildTenantPackageSchemaPreset,
  describeProfileTruncation,
  isProfileReportTruncated,
} from './fileTemplate'

function makeColumn(columnIndex: number, name: string): ColumnProfile {
  return {
    columnIndex,
    name,
    nonEmptyCount: 10,
    emptyCount: 0,
    emptyRate: 0,
    minByteLen: 1,
    maxByteLen: 8,
    numericCount: 0,
    numericMin: null,
    numericMax: null,
    numericSum: null,
    distinctCapped: false,
    topValues: [],
  }
}

describe('fileTemplate & tenantPackage offline contract helpers', () => {
  it('builds tenant package schema preset with required columns', () => {
    const preset = buildTenantPackageSchemaPreset()
    expect(preset.schemaVersion).toBe('ottok-schema-v1')
    expect(preset.columnRules.length).toBeGreaterThanOrEqual(3)
    expect(preset.columnRules[0].required).toBe(true)
  })

  it('exports batch-console FileTemplate draft from schema contract', () => {
    const preset = buildTenantPackageSchemaPreset()
    const draft = buildBatchConsoleFileTemplate(preset, ',')
    expect(draft.templateVersion).toBe('file-template-draft-v1')
    expect(draft.templateCode).toBe('TENANT_PACKAGE_CHECKLIST')
    expect(draft.fields).toHaveLength(preset.columnRules.length)
    expect(draft.fields[0].nullable).toBe(false)
  })

  it('exports batch-console FileTemplate draft from column profile report', () => {
    const profile: FileProfileReport = {
      filePath: '/tmp/orders_daily.csv',
      totalRows: 100,
      columnCount: 2,
      omittedColumns: 0,
      truncatedHeaders: 0,
      elapsedMs: 5,
      columns: [
        {
          columnIndex: 0,
          name: 'order_id',
          nonEmptyCount: 100,
          emptyCount: 0,
          emptyRate: 0,
          minByteLen: 6,
          maxByteLen: 12,
          numericCount: 0,
          numericMin: null,
          numericMax: null,
          numericSum: null,
          distinctCapped: false,
          topValues: [],
        },
        {
          columnIndex: 1,
          name: 'amount',
          nonEmptyCount: 98,
          emptyCount: 2,
          emptyRate: 2,
          minByteLen: 4,
          maxByteLen: 10,
          numericCount: 98,
          numericMin: '1.00',
          numericMax: '999.99',
          numericSum: '12345.67',
          distinctCapped: false,
          topValues: [],
        },
      ],
    }

    expect(isProfileReportTruncated(profile)).toBe(false)
    const draft = buildBatchConsoleFileTemplate(profile, ',')
    expect(draft.templateCode).toBe('ORDERS_DAILY')
    expect(draft.fields[0]).toMatchObject({
      fieldName: 'order_id',
      dataType: 'STRING',
      maxLength: 12,
      nullable: false,
    })
    expect(draft.fields[1]).toMatchObject({
      fieldName: 'amount',
      dataType: 'DECIMAL',
      maxLength: 10,
      nullable: true,
    })
  })

  it('rejects truncated FileProfileReport when columns were omitted (1025 vs 1024)', () => {
    const columns = Array.from({ length: 1024 }, (_, idx) => makeColumn(idx, `col_${idx}`))
    const truncatedProfile: FileProfileReport = {
      filePath: '/tmp/wide_1025.csv',
      totalRows: 50,
      columnCount: 1025,
      omittedColumns: 1,
      truncatedHeaders: 0,
      elapsedMs: 12,
      columns,
    }

    expect(isProfileReportTruncated(truncatedProfile)).toBe(true)
    expect(describeProfileTruncation(truncatedProfile)).toContain('1024 / 1025')
    expect(describeProfileTruncation(truncatedProfile)).toContain('已省略 1 列')
    expect(() => buildBatchConsoleFileTemplate(truncatedProfile, ',')).toThrow(
      /列级画像已截断.*1024 \/ 1025.*已省略 1 列/,
    )
  })

  it('rejects FileProfileReport when columnCount exceeds columns.length even if omittedColumns is absent', () => {
    const legacyTruncated: FileProfileReport = {
      filePath: '/tmp/legacy_wide.csv',
      totalRows: 20,
      columnCount: 5,
      elapsedMs: 3,
      columns: [makeColumn(0, 'a'), makeColumn(1, 'b')],
    }

    expect(isProfileReportTruncated(legacyTruncated)).toBe(true)
    expect(() => buildBatchConsoleFileTemplate(legacyTruncated, ',')).toThrow(/2 \/ 5.*已省略 3 列/)
  })

  it('rejects FileProfileReport when truncatedHeaders is greater than 0', () => {
    const headerTruncatedProfile: FileProfileReport = {
      filePath: '/tmp/long_headers.csv',
      totalRows: 10,
      columnCount: 2,
      omittedColumns: 0,
      truncatedHeaders: 2,
      elapsedMs: 4,
      columns: [makeColumn(0, 'long_header_a…#12345678'), makeColumn(1, 'long_header_b…#87654321')],
    }

    expect(isProfileReportTruncated(headerTruncatedProfile)).toBe(true)
    expect(describeProfileTruncation(headerTruncatedProfile)).toContain('2 个超长表头已截断')
    expect(() => buildBatchConsoleFileTemplate(headerTruncatedProfile, ',')).toThrow(
      /列级画像已截断.*2 个超长表头已截断/,
    )
  })

  it('disambiguates colliding normalized field names cleanly without silent overwrites', () => {
    const duplicateProfile: FileProfileReport = {
      filePath: '/tmp/dup_headers.csv',
      totalRows: 10,
      columnCount: 6,
      omittedColumns: 0,
      truncatedHeaders: 0,
      elapsedMs: 2,
      columns: [
        makeColumn(0, ' amount '),
        makeColumn(1, 'amount'),
        makeColumn(2, 'Amount'),
        makeColumn(3, 'amount_2'),
        makeColumn(4, '   '),
        makeColumn(5, 'col_4'),
      ],
    }

    const draft = buildBatchConsoleFileTemplate(duplicateProfile, ',')
    const names = draft.fields.map((field) => field.fieldName)
    expect(names).toEqual(['amount', 'amount_2', 'Amount_3', 'amount_2_2', 'col_4', 'col_4_2'])
    const lowerSet = new Set(names.map((name) => name.toLowerCase()))
    expect(lowerSet.size).toBe(names.length)
  })
})
