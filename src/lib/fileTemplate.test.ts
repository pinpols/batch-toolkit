import { describe, expect, it } from 'vitest'

import type { FileProfileReport } from '@/types/toolkit'

import { buildBatchConsoleFileTemplate, buildTenantPackageSchemaPreset } from './fileTemplate'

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
})
