import { formatBytes } from '@/lib/format'
import type { LogAnalyzeReport } from '@/types/ops'
import type { FileInspectReport, ReconcileReport } from '@/types/toolkit'

function nowIso(): string {
  return new Date().toISOString()
}

export function formatInspectReportMarkdown(report: FileInspectReport): string {
  const lines: string[] = [
    '# OttoK 文件预检诊断报告',
    '',
    `- 生成时间：${nowIso()}`,
    `- 目标文件：\`${report.fileName}\``,
    `- 文件体积：${formatBytes(report.byteSize)}（${report.byteSize.toLocaleString()} bytes）`,
    `- 总行数：${report.lineCount.toLocaleString()}（空行 ${report.blankLines.toLocaleString()}）`,
    `- SHA-256：\`${report.sha256}\``,
    `- 换行符 / BOM：${report.lineEnding} / ${report.hasUtf8Bom ? '含 UTF-8 BOM' : '无 BOM'}`,
    `- 健康结论：${report.healthy ? '✅ 通过' : '❌ 存在异常'}`,
    `- 耗时 / 吞吐：${report.elapsedMs} ms / ${report.throughputMbS.toFixed(1)} MB/s`,
    '',
    '## 异常统计',
    '',
    `| 指标 | 数量 |`,
    `| --- | ---: |`,
    `| 非法 UTF-8 行 | ${report.invalidUtf8Lines} |`,
    `| 格式/列数/定长异常行 | ${report.formatMismatchLines} |`,
  ]
  if (report.issues.length > 0) {
    lines.push('', `## 异常样例（前 ${report.issues.length} 条）`, '')
    lines.push('| 行号 | 类型 | 详情 |', '| ---: | --- | --- |')
    for (const issue of report.issues) {
      lines.push(`| ${issue.lineNumber} | ${issue.kind} | ${issue.detail} |`)
    }
  }
  return `${lines.join('\n')}\n`
}

export function formatReconcileReportMarkdown(report: ReconcileReport): string {
  const lines: string[] = [
    '# OttoK 离线双文件对账报告',
    '',
    `- 生成时间：${nowIso()}`,
    `- 左表（基准）：\`${report.leftFile}\`（${report.leftRecords.toLocaleString()} 行）`,
    `- 右表（目标）：\`${report.rightFile}\`（${report.rightRecords.toLocaleString()} 行）`,
    `- 对账结论：${report.identical ? '✅ 完全一致' : '❌ 存在差异'}`,
    `- 耗时：${report.elapsedMs} ms`,
    '',
    '## 对账汇总',
    '',
    '| 指标 | 数量 |',
    '| --- | ---: |',
    `| 完全一致 | ${report.matchedCount.toLocaleString()} |`,
    `| 仅左表存在 | ${report.leftOnlyCount.toLocaleString()} |`,
    `| 仅右表存在 | ${report.rightOnlyCount.toLocaleString()} |`,
    `| 同键字段差异 | ${report.mismatchCount.toLocaleString()} |`,
  ]
  if (report.diffs.length > 0) {
    lines.push('', `## 差异样例（前 ${report.diffs.length} 条）`, '')
    lines.push('| 主键 | 差异类型 | 左表行 | 右表行 | 详情 |', '| --- | --- | ---: | ---: | --- |')
    for (const d of report.diffs) {
      lines.push(
        `| \`${d.key}\` | ${d.kind} | ${d.leftLine ?? '-'} | ${d.rightLine ?? '-'} | ${d.detail} |`,
      )
    }
  }
  return `${lines.join('\n')}\n`
}

export function formatLogAnalyzeReportMarkdown(report: LogAnalyzeReport): string {
  const lines: string[] = [
    '# OttoK 运维大日志诊断报告',
    '',
    `- 生成时间：${nowIso()}`,
    `- 日志文件：\`${report.path}\`（${formatBytes(report.fileSizeBytes)}）`,
    `- 时间跨度：${report.firstTimestamp ?? '-'} → ${report.lastTimestamp ?? '-'}`,
    `- 耗时：${report.elapsedMs} ms`,
    '',
    '## 事件统计',
    '',
    '| 指标 | 数量 |',
    '| --- | ---: |',
    `| 总行数 | ${report.totalLines.toLocaleString()} |`,
    `| 日志事件总数 | ${report.totalEvents.toLocaleString()} |`,
    `| ERROR 事件 | ${report.errorEvents.toLocaleString()} |`,
    `| WARN 事件 | ${report.warnEvents.toLocaleString()} |`,
    `| 多行异常栈事件 | ${report.multilineEvents.toLocaleString()} |`,
  ]
  if (report.topErrors.length > 0) {
    lines.push('', `## 异常指纹排行（TOP ${report.topErrors.length}）`, '')
    for (const [idx, c] of report.topErrors.entries()) {
      lines.push(
        `### ${idx + 1}. \`${c.fingerprint}\`（${c.count} 次）`,
        `- 首现：${c.firstSeen} ｜ 末现：${c.lastSeen} ｜ 样例行号：#${c.sampleLine}`,
        '```text',
        c.sampleSnippet,
        '```',
        '',
      )
    }
  }
  return `${lines.join('\n')}\n`
}
