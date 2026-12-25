import type { FileProfileReport, OttokSchemaContract } from '@/types/toolkit'

export interface BatchConsoleFieldDraft {
  fieldName: string
  columnIndex: number
  dataType: 'STRING' | 'DECIMAL' | 'DATE'
  maxLength: number | null
  nullable: boolean
}

export interface BatchConsoleFileTemplateDraft {
  templateVersion: 'file-template-draft-v1'
  templateCode: string
  templateName: string
  fileFormat: 'DELIMITED'
  delimiter: string
  charset: 'UTF-8'
  hasHeader: boolean
  fields: BatchConsoleFieldDraft[]
}

/**
 * 将 OttoK 推导的 Schema 契约或列级画像导出为 `batch-console` 可直接导入的 FileTemplate 草案 JSON。
 */
export function buildBatchConsoleFileTemplate(
  source: OttokSchemaContract | FileProfileReport,
  delimiter = ',',
): BatchConsoleFileTemplateDraft {
  if ('columnRules' in source) {
    return {
      templateVersion: 'file-template-draft-v1',
      templateCode: source.name.toUpperCase().replace(/[^A-Z0-9_]+/g, '_'),
      templateName: source.name,
      fileFormat: 'DELIMITED',
      delimiter: source.delimiter || delimiter,
      charset: 'UTF-8',
      hasHeader: source.hasHeader,
      fields: source.columnRules.map((r) => ({
        fieldName: r.name,
        columnIndex: r.columnIndex,
        dataType: r.isoDate ? 'DATE' : r.numericOnly ? 'DECIMAL' : 'STRING',
        maxLength: r.maxLen,
        nullable: !r.required,
      })),
    }
  }

  const baseName =
    source.filePath
      .split(/[\\/]/)
      .pop()
      ?.replace(/\.[^.]+$/, '') || 'BATCH_FILE'
  return {
    templateVersion: 'file-template-draft-v1',
    templateCode: baseName.toUpperCase().replace(/[^A-Z0-9_]+/g, '_'),
    templateName: baseName,
    fileFormat: 'DELIMITED',
    delimiter,
    charset: 'UTF-8',
    hasHeader: true,
    fields: source.columns.map((c) => ({
      fieldName: c.name,
      columnIndex: c.columnIndex,
      dataType: c.numericCount > 0 && c.numericCount === c.nonEmptyCount ? 'DECIMAL' : 'STRING',
      maxLength: c.maxByteLen > 0 ? c.maxByteLen : null,
      nullable: c.emptyCount > 0,
    })),
  }
}

/**
 * 生成对齐 `batch-console` 租户配置包上传前自检的预设规则模板。
 */
export function buildTenantPackageSchemaPreset(): OttokSchemaContract {
  return {
    schemaVersion: 'ottok-schema-v1',
    name: 'tenant_package_checklist',
    description: '租户配置包上传前离线自检模板（检查主键、编码、状态与必填列）',
    delimiter: ',',
    csvQuoted: true,
    hasHeader: true,
    amountColumn: null,
    trailer: null,
    columnRules: [
      {
        columnIndex: 0,
        name: 'code',
        required: true,
        minLen: 2,
        maxLen: 64,
        numericOnly: false,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 1,
        name: 'name',
        required: true,
        minLen: 1,
        maxLen: 128,
        numericOnly: false,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 2,
        name: 'enabled',
        required: true,
        minLen: null,
        maxLen: null,
        numericOnly: false,
        isoDate: false,
        allowedValues: ['true', 'false', '1', '0', 'Y', 'N'],
      },
    ],
  }
}
