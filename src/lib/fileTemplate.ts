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

/** 计算列级画像实际被省略的列数（兼容未返回 omittedColumns 的旧版载荷）。 */
export function getProfileOmittedColumns(report: FileProfileReport): number {
  const declaredOmitted = report.omittedColumns ?? 0
  const observedOmitted = Math.max(0, report.columnCount - report.columns.length)
  return Math.max(declaredOmitted, observedOmitted)
}

/** 判断列级画像报告是否发生列截断或超长表头截断。 */
export function isProfileReportTruncated(report: FileProfileReport): boolean {
  return (
    (report.omittedColumns ?? 0) > 0 ||
    report.columnCount > report.columns.length ||
    (report.truncatedHeaders ?? 0) > 0
  )
}

/** 生成面向界面与错误提示的截断范围摘要。 */
export function describeProfileTruncation(report: FileProfileReport): string {
  const parts: string[] = []
  const omitted = getProfileOmittedColumns(report)
  const truncatedHeaders = report.truncatedHeaders ?? 0

  if (omitted > 0) {
    parts.push(
      `仅统计前 ${report.columns.length} / ${report.columnCount} 列（已省略 ${omitted} 列）`,
    )
  }
  if (truncatedHeaders > 0) {
    parts.push(`含 ${truncatedHeaders} 个超长表头已截断`)
  }
  return parts.join('，')
}

function normalizeFieldName(rawName: string, columnIndex: number): string {
  const trimmed = rawName.trim()
  return trimmed.length > 0 ? trimmed : `col_${columnIndex}`
}

function allocateUniqueFieldName(
  rawName: string,
  columnIndex: number,
  usedKeys: Set<string>,
): string {
  const base = normalizeFieldName(rawName, columnIndex)
  const baseKey = base.toLowerCase()
  if (!usedKeys.has(baseKey)) {
    usedKeys.add(baseKey)
    return base
  }
  let suffix = 2
  while (usedKeys.has(`${baseKey}_${suffix}`)) {
    suffix += 1
  }
  const uniqueName = `${base}_${suffix}`
  usedKeys.add(`${baseKey}_${suffix}`)
  return uniqueName
}

/**
 * 将 OttoK 推导的 Schema 契约或列级画像导出为 `batch-console` 可直接导入的 FileTemplate 草案 JSON。
 */
export function buildBatchConsoleFileTemplate(
  source: OttokSchemaContract | FileProfileReport,
  delimiter = ',',
): BatchConsoleFileTemplateDraft {
  const usedFieldKeys = new Set<string>()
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
        fieldName: allocateUniqueFieldName(r.name, r.columnIndex, usedFieldKeys),
        columnIndex: r.columnIndex,
        dataType: r.isoDate ? 'DATE' : r.numericOnly ? 'DECIMAL' : 'STRING',
        maxLength: r.maxLen,
        nullable: !r.required,
      })),
    }
  }

  if (isProfileReportTruncated(source)) {
    const detail = describeProfileTruncation(source)
    throw new Error(
      `列级画像已截断（${detail}），无法导出完整的 FileTemplate 草案，请改用完整 Schema 契约导出。`,
    )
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
      fieldName: allocateUniqueFieldName(c.name, c.columnIndex, usedFieldKeys),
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
