import type { FileInspectReport } from '@/types/toolkit'

/** 将字节数格式化为人类可读的 B / KB / MB / GB 字符串。 */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let value = bytes / 1024
  let unitIndex = 0
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024
    unitIndex += 1
  }
  return `${value.toFixed(value >= 100 ? 1 : 2)} ${units[unitIndex]}`
}

/** 将毫秒耗时格式化为可读字符串。 */
export function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms} ms`
  return `${(ms / 1000).toFixed(2)} s`
}

/** 计算安全百分比（0 ~ 100）。 */
export function calcProgressPercent(done: number, total: number): number {
  if (total <= 0) return 0
  return Math.max(0, Math.min(100, Math.round((done / total) * 100)))
}

/** 按 RFC 4180 解析单行分隔符文本，供表格预览视图使用。 */
export function parseDelimitedRow(line: string, delimiter: string, csvQuoted = true): string[] {
  if (!delimiter) return [line]
  if (!csvQuoted) return line.split(delimiter)

  const fields: string[] = []
  let current = ''
  let inQuotes = false
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i]
    if (ch === '"') {
      if (inQuotes && line[i + 1] === '"') {
        current += '"'
        i += 1
      } else {
        inQuotes = !inQuotes
      }
    } else if (ch === delimiter && !inQuotes) {
      fields.push(current)
      current = ''
    } else {
      current += ch
    }
  }
  fields.push(current)
  return fields
}

/** 基于源文件路径派生同目录输出文件名（如 `/a/orders.csv` -> `/a/orders.clean.csv`）。 */
export function deriveSiblingPath(sourcePath: string, suffix: string): string {
  if (!sourcePath) return ''
  const lastSlash = Math.max(sourcePath.lastIndexOf('/'), sourcePath.lastIndexOf('\\'))
  const lastDot = sourcePath.lastIndexOf('.')
  if (lastDot > lastSlash) {
    return `${sourcePath.slice(0, lastDot)}.${suffix}${sourcePath.slice(lastDot)}`
  }
  return `${sourcePath}.${suffix}`
}

/** 生成用于工单/排查的 Markdown 预检报告。 */
export function buildInspectMarkdownReport(report: FileInspectReport): string {
  const lines = [
    `# OttoK 文件预检报告 — ${report.fileName}`,
    '',
    `- **结论**：${report.healthy ? '通过（未发现编码或格式异常）' : '存在异常'}`,
    `- **文件大小**：${formatBytes(report.byteSize)}（${report.byteSize.toLocaleString()} B）`,
    `- **总行数**：${report.lineCount.toLocaleString()}（空行 ${report.blankLines.toLocaleString()}）`,
    `- **UTF-8 BOM**：${report.hasUtf8Bom ? '包含 BOM' : '无'}`,
    `- **换行符风格**：${report.lineEnding}`,
    `- **非法 UTF-8 行**：${report.invalidUtf8Lines}`,
    `- **格式不匹配行**：${report.formatMismatchLines}`,
    `- **SHA-256**：\`${report.sha256}\``,
    `- **扫描耗时 / 吞吐**：${formatDuration(report.elapsedMs)} / ${report.throughputMbS} MB/s`,
    '',
  ]
  if (report.issues.length > 0) {
    lines.push('## 异常行明细', '', '| 行号 | 类型 | 详情 |', '| --- | --- | --- |')
    for (const issue of report.issues) {
      lines.push(`| ${issue.lineNumber} | \`${issue.kind}\` | ${issue.detail} |`)
    }
    lines.push('')
  }
  return lines.join('\n')
}
