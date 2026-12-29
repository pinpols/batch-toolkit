import { useLayoutEffect, useRef, useState } from 'react'
import { Download, FolderOpen, Play, Plus, Trash2, Workflow } from 'lucide-react'

import { UiBadge } from '@/components/ui/UiBadge'
import { UiButton } from '@/components/ui/UiButton'
import { UiTabs } from '@/components/ui/UiTabs'
import { CronToolsCard } from '@/features/recipe/CronToolsCard'
import { RecipeFlowPreview } from '@/features/recipe/RecipeFlowPreview'
import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'
import { formatDuration } from '@/lib/format'
import {
  createTaskId,
  pickLocalDirectory,
  pickLocalFile,
  pickSavePath,
  readTextFile,
  runRecipe,
  writeTextFile,
} from '@/lib/ipc'
import { taskOutcomeFromError, type TaskOutcome } from '@/stores/taskQueue'
import type { OttokRecipe, RecipeRunReport, RecipeStep, TaskProgress } from '@/types/toolkit'

type RecipeSubTab = 'recipe' | 'cron'
type RecipePreset = 'clean' | 'gbk' | 'maskSplit' | 'custom'

const SUB_TABS: ReadonlyArray<{ id: RecipeSubTab; label: string }> = [
  { id: 'recipe', label: '自动流程' },
  { id: 'cron', label: '定时推演' },
]

const PRESET_CARDS: Array<{
  id: 'clean' | 'gbk' | 'maskSplit'
  title: string
  desc: string
}> = [
  { id: 'clean', title: '标准清理出包', desc: '统一换行 → 坏行分离 → 生成 .chk' },
  { id: 'gbk', title: '旧编码转 UTF-8', desc: 'GB18030 转码 → 坏行分离 → 生成 .chk' },
  { id: 'maskSplit', title: '脱敏并拆分', desc: '隐私脱敏 → 按行数拆分并附 .chk' },
]

const STEP_LABELS: Record<RecipeStep['kind'], string> = {
  TRANSCODE: '编码转换（自动/GB18030 → UTF-8）',
  NORMALIZE: '清理文件头并统一换行（LF）',
  CLEAN: '分离正常行与异常行（.clean / .bad）',
  MASK: '敏感信息脱敏（姓名 / 手机号）',
  SPLIT: '大文件拆分（每 100,000 行）',
  COMPRESS_GZIP: '压缩为 .gz 文件',
  GENERATE_CHK: '生成 .chk 校验清单（SHA-256）',
}

const STEP_KINDS: RecipeStep['kind'][] = [
  'TRANSCODE',
  'NORMALIZE',
  'CLEAN',
  'MASK',
  'SPLIT',
  'COMPRESS_GZIP',
  'GENERATE_CHK',
]

function generateChkStep(): RecipeStep {
  return {
    kind: 'GENERATE_CHK',
    schema_version: null,
    biz_date: null,
    batch_no: null,
    file_group_code: null,
    tenant_id: null,
  }
}

function presetSteps(kind: 'clean' | 'gbk' | 'maskSplit', delimiter: string): RecipeStep[] {
  const delim = delimiter || ','
  if (kind === 'clean') {
    return [
      { kind: 'NORMALIZE', target_line_ending: 'LF', strip_utf8_bom: true },
      { kind: 'CLEAN', delimiter: delim, csv_quoted: true },
      generateChkStep(),
    ]
  }
  if (kind === 'gbk') {
    return [
      {
        kind: 'TRANSCODE',
        source_encoding: 'GB18030',
        target_line_ending: 'LF',
        strip_utf8_bom: true,
      },
      { kind: 'CLEAN', delimiter: delim, csv_quoted: true },
      generateChkStep(),
    ]
  }
  return [
    {
      kind: 'MASK',
      delimiter: delim,
      has_header: true,
      rules: [
        { columnIndex: 2, strategy: 'NAME' },
        { columnIndex: 3, strategy: 'PHONE' },
      ],
    },
    { kind: 'SPLIT', max_lines: 100000, preserve_header: true, generate_chk: true },
  ]
}

function createStep(kind: RecipeStep['kind'], delimiter: string): RecipeStep {
  const delim = delimiter || ','
  switch (kind) {
    case 'TRANSCODE':
      return {
        kind: 'TRANSCODE',
        source_encoding: 'AUTO',
        target_line_ending: 'LF',
        strip_utf8_bom: true,
      }
    case 'NORMALIZE':
      return { kind: 'NORMALIZE', target_line_ending: 'LF', strip_utf8_bom: true }
    case 'CLEAN':
      return { kind: 'CLEAN', delimiter: delim, csv_quoted: true }
    case 'MASK':
      return {
        kind: 'MASK',
        delimiter: delim,
        has_header: true,
        rules: [{ columnIndex: 2, strategy: 'PHONE' }],
      }
    case 'SPLIT':
      return { kind: 'SPLIT', max_lines: 100000, preserve_header: true, generate_chk: true }
    case 'COMPRESS_GZIP':
      return { kind: 'COMPRESS_GZIP', generate_chk: true }
    case 'GENERATE_CHK':
      return generateChkStep()
  }
}

export interface RecipePanelProps {
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

/** 离线流程编排：预设/自定义多步流水线预览与执行、配方导入导出、定时推演。 */
export function RecipePanel({
  filePath,
  fileVersion = 0,
  delimiter,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: RecipePanelProps) {
  const [activeSubTab, setActiveSubTab] = useState<RecipeSubTab>('recipe')
  const [activePreset, setActivePreset] = useState<RecipePreset>('clean')
  const [recipeName, setRecipeName] = useState('标准入库清洗与出包')
  const [steps, setSteps] = useState<RecipeStep[]>(() => presetSteps('clean', ','))
  const [newStepKind, setNewStepKind] = useState<RecipeStep['kind']>('TRANSCODE')
  const [report, setReport] = useState<RecipeRunReport | null>(null)
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(
    buildFileScopeKey(filePath, fileVersion),
  )
  const [prevScopeVersion, setPrevScopeVersion] = useState(scopeVersion)
  if (prevScopeVersion !== scopeVersion) {
    setPrevScopeVersion(scopeVersion)
    setReport(null)
  }
  const filePathRef = useRef(filePath)
  const busyRef = useRef(busy)
  useLayoutEffect(() => {
    filePathRef.current = filePath
    busyRef.current = busy
  }, [busy, filePath])

  function applyPreset(kind: 'clean' | 'gbk' | 'maskSplit') {
    setActivePreset(kind)
    if (kind === 'clean') setRecipeName('标准入库清洗与出包')
    else if (kind === 'gbk') setRecipeName('老系统 GB18030 转码入库')
    else setRecipeName('生产样本脱敏与分片外发')
    setSteps(presetSteps(kind, delimiter))
  }

  function addStep() {
    setActivePreset('custom')
    setSteps((prev) => [...prev, createStep(newStepKind, delimiter)])
  }

  function removeStep(idx: number) {
    setActivePreset('custom')
    setSteps((prev) => prev.filter((_, index) => index !== idx))
  }

  function buildRecipe(): OttokRecipe {
    return {
      recipeVersion: 'ottok-recipe-v1',
      name: recipeName.trim() || '自定义流水线',
      steps,
    }
  }

  async function importRecipeFile() {
    const selected = await pickLocalFile()
    if (!selected) return
    try {
      const raw = await readTextFile(selected)
      const parsed = JSON.parse(raw) as OttokRecipe
      if (!Array.isArray(parsed.steps)) {
        onNotify('error', 'Recipe JSON 缺少 steps 数组')
        return
      }
      const nextName = parsed.name || '已导入流水线'
      setRecipeName(nextName)
      setSteps(parsed.steps)
      onNotify('info', `已导入流水线配方：${nextName}（${parsed.steps.length} 步）`)
    } catch (error) {
      onNotify('error', `导入 Recipe 失败：${String(error)}`)
    }
  }

  async function exportRecipeFile() {
    const target = await pickSavePath('pipeline.ottok-recipe.json')
    if (!target) return
    try {
      await writeTextFile(target, JSON.stringify(buildRecipe(), null, 2))
      onNotify('info', `已导出 Recipe 配方至：${target}`)
    } catch (error) {
      onNotify('error', String(error))
    }
  }

  async function executeRecipe() {
    if (!filePath || busy || steps.length === 0) return
    const requestPath = filePath
    const requestVersion = captureVersion()
    const recipeSnapshot = buildRecipe()
    const outDir = await pickLocalDirectory()
    if (
      !outDir ||
      !isVersionCurrent(requestVersion) ||
      filePathRef.current !== requestPath ||
      busyRef.current
    ) {
      return
    }
    setReport(null)
    const taskId = createTaskId('recipe')
    onTaskStart(taskId, `正在执行离线流水线：${recipeSnapshot.name}…`, requestPath)
    let outcome: TaskOutcome = { status: 'error', summary: '流水线执行未完成' }
    try {
      const result = await runRecipe(taskId, requestPath, outDir, recipeSnapshot, (progress) =>
        onTaskProgress(taskId, progress),
      )
      const summary = `流水线执行完成（共 ${result.stepResults.length} 步，耗时 ${formatDuration(result.elapsedMs)}）`
      outcome = { status: 'success', summary, outputPath: result.finalOutputPath || outDir }
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        setReport(result)
        onNotify('info', summary)
      }
    } catch (error) {
      outcome = taskOutcomeFromError(error)
      if (isVersionCurrent(requestVersion) && filePathRef.current === requestPath) {
        onNotify('error', String(error))
      }
    } finally {
      onTaskEnd(taskId, outcome)
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <UiTabs value={activeSubTab} items={SUB_TABS} onChange={setActiveSubTab} />

      {activeSubTab === 'cron' ? (
        <CronToolsCard />
      ) : (
        <>
          <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-3.5">
            <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2.5 border-b border-[var(--border)]/60 pb-2.5">
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <h2 className="text-[13px] font-semibold tracking-tight text-[var(--foreground)]">
                    一键多步自动处理
                  </h2>
                  <UiBadge tone="primary">流程模板 v1</UiBadge>
                </div>
                <p className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
                  把转码、清理、脱敏、拆分、压缩和生成 .chk 串成一条流程，保存后可反复使用
                </p>
              </div>
              <div className="flex flex-wrap gap-1.5">
                <UiButton size="sm" onClick={() => void importRecipeFile()}>
                  <FolderOpen className="h-3.5 w-3.5" /> 导入流程
                </UiButton>
                <UiButton size="sm" onClick={() => void exportRecipeFile()}>
                  <Download className="h-3.5 w-3.5" /> 保存流程
                </UiButton>
                <UiButton
                  variant="primary"
                  size="sm"
                  className="w-24 shrink-0 whitespace-nowrap"
                  disabled={busy || !filePath || steps.length === 0}
                  onClick={() => void executeRecipe()}
                >
                  <Play className="h-3.5 w-3.5" /> 开始执行
                </UiButton>
              </div>
            </div>

            <div className="mb-2.5 grid grid-cols-1 gap-2 @2xl:grid-cols-3">
              {PRESET_CARDS.map((preset) => (
                <button
                  key={preset.id}
                  type="button"
                  className={`flex cursor-pointer flex-col items-start rounded-lg border px-2.5 py-1.5 text-left transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50 ${
                    activePreset === preset.id
                      ? 'border-[var(--primary)]/50 bg-[var(--primary)]/10 text-[var(--foreground)]'
                      : 'border-[var(--border)] bg-[var(--canvas)]/60 text-[var(--foreground)]/85 hover:border-[var(--primary)]/35 hover:bg-[var(--muted)]/50'
                  }`}
                  onClick={() => applyPreset(preset.id)}
                >
                  <span className="text-xs font-medium">{preset.title}</span>
                  <span className="mt-0.5 text-[11px] text-[var(--muted-foreground)]">
                    {preset.desc}
                  </span>
                </button>
              ))}
            </div>

            <label className="mb-2.5 flex items-center gap-2.5 text-xs text-[var(--muted-foreground)]">
              <span className="shrink-0">流程名称</span>
              <input
                value={recipeName}
                onChange={(event) => setRecipeName(event.target.value)}
                className="ot-input h-7 flex-1"
                placeholder="输入流程名称"
              />
            </label>

            {steps.length > 0 && (
              <div className="mb-2.5">
                <RecipeFlowPreview steps={steps} stepLabels={STEP_LABELS} report={report} />
              </div>
            )}

            <div className="mt-2.5 flex flex-col gap-1.5">
              {steps.map((step, idx) => (
                <div
                  key={`${step.kind}-${idx}`}
                  className="flex items-center justify-between gap-3 rounded-lg border border-[var(--border)]/75 bg-[var(--canvas)]/55 px-2.5 py-1.5"
                >
                  <div className="flex items-center gap-2 text-xs">
                    <span className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[var(--primary)]/15 font-mono text-[11px] font-semibold text-[var(--primary)]">
                      {idx + 1}
                    </span>
                    <Workflow className="h-3.5 w-3.5 text-[var(--muted-foreground)]" />
                    <span className="font-medium text-[var(--foreground)]">
                      {STEP_LABELS[step.kind]}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-[var(--muted-foreground)] transition hover:bg-[var(--muted)] hover:text-[var(--destructive)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                    title="移除步骤"
                    aria-label="移除步骤"
                    onClick={() => removeStep(idx)}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>

            <div className="mt-2.5 flex flex-wrap items-center gap-2 border-t border-[var(--border)]/50 pt-2.5 text-xs">
              <select
                value={newStepKind}
                onChange={(event) => setNewStepKind(event.target.value as RecipeStep['kind'])}
                className="ot-select h-7 min-w-56"
                aria-label="新增步骤类型"
              >
                {STEP_KINDS.map((kind) => (
                  <option key={kind} value={kind}>
                    {STEP_LABELS[kind]}
                  </option>
                ))}
              </select>
              <UiButton size="sm" onClick={addStep}>
                <Plus className="h-3.5 w-3.5" /> 追加步骤
              </UiButton>
            </div>
          </section>

          {report && (
            <section className="rounded-xl border border-[var(--border)] bg-[var(--card)] p-4">
              <div className="mb-3 flex items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <UiBadge tone="success">执行成功</UiBadge>
                  <span className="text-xs font-medium text-[var(--foreground)]">
                    {report.recipeName}
                  </span>
                </div>
                <span className="font-mono text-xs tabular text-[var(--muted-foreground)]">
                  总耗时 {formatDuration(report.elapsedMs)}
                </span>
              </div>
              <div className="flex flex-col gap-2">
                {report.stepResults.map((item) => (
                  <div
                    key={item.stepIndex}
                    className="ot-tile flex flex-wrap items-center justify-between gap-2 text-xs"
                  >
                    <div className="flex items-center gap-2">
                      <UiBadge tone="primary">
                        #{item.stepIndex} {item.stepName}
                      </UiBadge>
                      <span>{item.summary}</span>
                    </div>
                    <span className="truncate font-mono text-[11px] text-[var(--muted-foreground)]">
                      {item.outputPath} · {formatDuration(item.elapsedMs)}
                    </span>
                  </div>
                ))}
              </div>
            </section>
          )}
        </>
      )}
    </div>
  )
}
