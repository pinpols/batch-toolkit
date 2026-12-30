import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import { DirectoryInspectTab } from '@/features/inspect/DirectoryInspectTab'
import { ProfileTab } from '@/features/inspect/ProfileTab'
import { SchemaContractTab } from '@/features/inspect/SchemaContractTab'
import type { InspectTaskCallbacks } from '@/features/inspect/types'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import {
  buildBatchConsoleFileTemplate,
  buildTenantPackageSchemaPreset,
  describeProfileTruncation,
  isProfileReportTruncated,
} from '@/lib/fileTemplate'
import { formatBytes } from '@/lib/format'
import {
  createTaskId,
  inferSchema,
  inspectDirectory,
  pickLocalDirectory,
  pickLocalFile,
  pickSavePath,
  profileFile,
  readTextFile,
  validateSchema,
  writeTextFile,
} from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type {
  DirectoryInspectReport,
  FileProfileReport,
  OttokSchemaContract,
  SchemaValidateReport,
} from '@/types/toolkit'

export interface InspectExtraTabsProps extends InspectTaskCallbacks {
  tab: 'schema' | 'profile' | 'directory'
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  droppedDir?: string
}

/** 预检扩展页签：保留规则契约、列级画像、目录巡检的本地状态与异步校验流程。 */
export function InspectExtraTabs({
  tab,
  filePath,
  fileVersion = 0,
  delimiter,
  busy,
  droppedDir,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: InspectExtraTabsProps) {
  const [schemaJson, setSchemaJson] = useState('')
  const [trailerEnabled, setTrailerEnabled] = useState(false)
  const [trailerCountCol, setTrailerCountCol] = useState('1')
  const [trailerAmountCol, setTrailerAmountCol] = useState('2')
  const [schemaReport, setSchemaReport] = useState<SchemaValidateReport | null>(null)
  const [profileTopK, setProfileTopK] = useState(5)
  const [profileReport, setProfileReport] = useState<FileProfileReport | null>(null)
  const [dirReport, setDirReport] = useState<DirectoryInspectReport | null>(null)
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setSchemaReport(null)
    setProfileReport(null)
  }
  const lastAutoDirRef = useRef('')
  const profileSeqRef = useRef(0)
  const dirSeqRef = useRef(0)
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)

  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
  }, [busy, filePath])

  const runDirInspect = useCallback(
    (overrideDir?: string) => {
      if (busyRef.current) return
      const dirPromise = overrideDir ? Promise.resolve(overrideDir) : pickLocalDirectory()
      dirPromise
        .then((dir) => {
          if (!dir || busyRef.current) return
          const seq = dirSeqRef.current + 1
          dirSeqRef.current = seq
          setDirReport(null)
          const taskId = createTaskId('dir-inspect')
          onTaskStart(taskId, '正在批量巡检目录下全部数据文件…', dir)
          let outcome: TaskOutcome = { status: 'error', summary: '目录巡检未完成' }
          inspectDirectory(taskId, dir, (progress) => onTaskProgress(taskId, progress))
            .then((report) => {
              const summary = `目录巡检完成：共 ${report.totalFiles} 个文件，健康 ${report.healthyFiles}，异常 ${report.unhealthyFiles}`
              outcome = { status: report.unhealthyFiles === 0 ? 'success' : 'error', summary }
              if (seq === dirSeqRef.current) {
                setDirReport(report)
                onNotify(report.unhealthyFiles === 0 ? 'info' : 'error', summary)
              }
            })
            .catch((error: unknown) => {
              outcome = taskOutcomeFromError(error)
              if (seq === dirSeqRef.current) onNotify('error', String(error))
            })
            .finally(() => {
              onTaskEnd(taskId, outcome)
            })
        })
        .catch((error: unknown) => {
          onNotify('error', String(error))
        })
    },
    [onNotify, onTaskEnd, onTaskProgress, onTaskStart],
  )

  useEffect(() => {
    if (!droppedDir || tab !== 'directory') return
    if (lastAutoDirRef.current === droppedDir) return
    if (busy) return
    lastAutoDirRef.current = droppedDir
    runDirInspect(droppedDir)
  }, [busy, droppedDir, runDirInspect, tab])

  async function handleInferSchema() {
    if (!filePath) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    try {
      const contract = await inferSchema(requestPath, delimiter || ',', true)
      if (!isVersionCurrent(requestVersion) || filePathRef.current !== requestPath) return
      setSchemaJson(JSON.stringify(contract, null, 2))
      onNotify('info', `已从表头推导 ${contract.columnRules.length} 列 Schema 模板`)
    } catch (error) {
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        onNotify('error', String(error))
      }
    }
  }

  async function handleImportSchema() {
    const selected = await pickLocalFile()
    if (!selected) return
    try {
      setSchemaJson(await readTextFile(selected))
      onNotify('info', `已加载契约文件：${selected}`)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  async function handleExportSchema() {
    if (!schemaJson.trim()) return
    const target = await pickSavePath('contract.ottok-schema.json')
    if (!target) return
    try {
      await writeTextFile(target, schemaJson)
      onNotify('info', `Schema 契约已导出至：${target}`)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  function handleLoadTenantPackagePreset() {
    setSchemaJson(JSON.stringify(buildTenantPackageSchemaPreset(), null, 2))
    onNotify('info', '已加载租户配置包上传前自检模板')
  }

  async function handleExportFileTemplateFromSchema() {
    if (!schemaJson.trim()) return
    try {
      const parsed = JSON.parse(schemaJson) as OttokSchemaContract
      const draft = buildBatchConsoleFileTemplate(parsed, delimiter || ',')
      const target = await pickSavePath(`${draft.templateName}.file-template.json`)
      if (!target) return
      await writeTextFile(target, JSON.stringify(draft, null, 2))
      onNotify('info', `已导出 batch-console FileTemplate 草案：${target}`)
    } catch (error) {
      onNotify('error', `导出模板草案失败：${String(error)}`)
    }
  }

  async function handleExportFileTemplateFromProfile() {
    if (!profileReport) return
    if (isProfileReportTruncated(profileReport)) {
      onNotify(
        'error',
        `列级画像已截断（${describeProfileTruncation(profileReport)}），已阻止导出不完整的 FileTemplate 草案`,
      )
      return
    }
    const requestPath = filePath
    const requestVersion = captureVersion()
    const snapshotSeq = profileSeqRef.current
    let draft: ReturnType<typeof buildBatchConsoleFileTemplate>
    try {
      draft = buildBatchConsoleFileTemplate(profileReport, delimiter || ',')
    } catch (error) {
      onNotify('error', error instanceof Error ? error.message : String(error))
      return
    }
    const target = await pickSavePath(`${draft.templateName}.file-template.json`)
    if (
      !target ||
      !isVersionCurrent(requestVersion) ||
      profileSeqRef.current !== snapshotSeq ||
      filePathRef.current !== requestPath
    ) {
      return
    }
    try {
      await writeTextFile(target, JSON.stringify(draft, null, 2))
      onNotify('info', `已从列级统计导出 batch-console FileTemplate 草案：${target}`)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  async function runSchemaValidate() {
    if (!filePath || busy || !schemaJson.trim()) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    let parsed: OttokSchemaContract
    try {
      parsed = JSON.parse(schemaJson) as OttokSchemaContract
    } catch (error) {
      onNotify('error', `Schema JSON 解析失败：${String(error)}`)
      return
    }
    if (trailerEnabled) {
      parsed.trailer = {
        enabled: true,
        delimiter: parsed.delimiter || ',',
        countColumn: trailerCountCol.trim() ? Number(trailerCountCol) : null,
        amountColumn: trailerAmountCol.trim() ? Number(trailerAmountCol) : null,
      }
    }
    setSchemaReport(null)
    const taskId = createTaskId('schema')
    onTaskStart(taskId, `正在按契约 ${parsed.name} 校验文件…`, requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: 'Schema 校验未完成' }
    try {
      const report = await validateSchema(taskId, requestPath, parsed, (progress) =>
        onTaskProgress(taskId, progress),
      )
      const summary = report.rulesReport.passed
        ? `Schema 契约校验通过（${report.rulesReport.dataRecords.toLocaleString()} 条）`
        : `Schema 校验发现 ${report.rulesReport.violationCount} 处违规`
      outcome = { status: report.rulesReport.passed ? 'success' : 'error', summary }
      if (!isVersionCurrent(requestVersion) || filePathRef.current !== requestPath) return
      setSchemaReport(report)
      onNotify(report.rulesReport.passed ? 'info' : 'error', summary)
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function runProfile() {
    if (!filePath || busy) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const seq = profileSeqRef.current + 1
    profileSeqRef.current = seq
    setProfileReport(null)
    const taskId = createTaskId('profile')
    onTaskStart(taskId, '正在流式生成列级数据画像…', requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '列级画像未完成' }
    try {
      const report = await profileFile(
        taskId,
        requestPath,
        {
          delimiter: delimiter || ',',
          csvQuoted: true,
          hasHeader: true,
          topK: Math.max(1, Math.min(20, Number(profileTopK) || 5)),
        },
        (progress) => onTaskProgress(taskId, progress),
      )
      const truncationSuffix = isProfileReportTruncated(report)
        ? `（${describeProfileTruncation(report)}）`
        : ''
      const summary = `画像完成：${report.columnCount} 列 / ${report.totalRows.toLocaleString()} 行${truncationSuffix}`
      outcome = { status: 'success', summary }
      if (
        !isVersionCurrent(requestVersion) ||
        seq !== profileSeqRef.current ||
        filePathRef.current !== requestPath
      ) {
        return
      }
      setProfileReport(report)
      onNotify('info', summary)
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (
        isVersionCurrent(requestVersion) &&
        seq === profileSeqRef.current &&
        filePathRef.current === requestPath
      ) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  async function exportDirMarkdown() {
    if (!dirReport) return
    const snapshot = dirReport
    const snapshotSeq = dirSeqRef.current
    const target = await pickSavePath('directory-health-report.md')
    if (!target || dirSeqRef.current !== snapshotSeq) return
    const lines = [
      `# OttoK 目录批量体检报告`,
      ``,
      `- 目录：\`${snapshot.directory}\``,
      `- 文件总数：${snapshot.totalFiles}（健康 ${snapshot.healthyFiles} / 异常 ${snapshot.unhealthyFiles}）`,
      `- 总体积：${formatBytes(snapshot.totalBytes)} · 总行数：${snapshot.totalLines.toLocaleString()}`,
      ``,
      `| 文件名 | 大小 | 行数 | 换行 | 状态 | 非法 UTF-8 | 错列/定长 |`,
      `| --- | ---: | ---: | --- | --- | ---: | ---: |`,
      ...snapshot.items.map(
        (item) =>
          `| ${item.fileName} | ${formatBytes(item.byteSize)} | ${item.lineCount} | ${item.lineEnding} | ${item.healthy ? '健康' : '异常'} | ${item.invalidUtf8Lines} | ${item.formatMismatchLines} |`,
      ),
    ]
    try {
      await writeTextFile(target, lines.join('\n'))
      onNotify('info', `目录体检报告已导出至：${target}`)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  if (tab === 'schema') {
    return (
      <SchemaContractTab
        filePath={filePath}
        busy={busy}
        schemaJson={schemaJson}
        schemaReport={schemaReport}
        trailerEnabled={trailerEnabled}
        trailerCountCol={trailerCountCol}
        trailerAmountCol={trailerAmountCol}
        onSchemaJsonChange={setSchemaJson}
        onTrailerEnabledChange={setTrailerEnabled}
        onTrailerCountColChange={setTrailerCountCol}
        onTrailerAmountColChange={setTrailerAmountCol}
        onImportSchema={() => void handleImportSchema()}
        onRunValidate={() => void runSchemaValidate()}
        onInferSchema={() => void handleInferSchema()}
        onLoadTenantPreset={handleLoadTenantPackagePreset}
        onExportSchema={() => void handleExportSchema()}
        onExportTemplateFromSchema={() => void handleExportFileTemplateFromSchema()}
      />
    )
  }

  if (tab === 'profile') {
    return (
      <ProfileTab
        filePath={filePath}
        busy={busy}
        profileTopK={profileTopK}
        profileReport={profileReport}
        onTopKChange={setProfileTopK}
        onRunProfile={() => void runProfile()}
        onExportTemplateFromProfile={() => void handleExportFileTemplateFromProfile()}
      />
    )
  }

  return (
    <DirectoryInspectTab
      busy={busy}
      dirReport={dirReport}
      onRunDirectoryInspect={() => runDirInspect()}
      onExportDirectoryMarkdown={() => void exportDirMarkdown()}
    />
  )
}
