import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { RecipePanel, type RecipePanelProps } from '@/features/recipe/RecipePanel'
import type { RecipeRunReport } from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  pickLocalFile: vi.fn(),
  pickLocalDirectory: vi.fn(),
  pickSavePath: vi.fn(),
  readTextFile: vi.fn(),
  runRecipe: vi.fn(),
  writeTextFile: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  createTaskId: (prefix: string) => `${prefix}-test`,
  pickLocalFile: (...args: unknown[]) => mocks.pickLocalFile(...args),
  pickLocalDirectory: (...args: unknown[]) => mocks.pickLocalDirectory(...args),
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  readTextFile: (...args: unknown[]) => mocks.readTextFile(...args),
  runRecipe: (...args: unknown[]) => mocks.runRecipe(...args),
  writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
}))

function baseProps(overrides: Partial<RecipePanelProps> = {}): RecipePanelProps {
  return {
    filePath: '/tmp/orders.csv',
    delimiter: '|',
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
}

function reportFixture(): RecipeRunReport {
  return {
    recipeName: '标准入库清洗与出包',
    inputPath: '/tmp/orders.csv',
    finalOutputPath: '/mock/out/orders.csv.chk',
    elapsedMs: 2500,
    stepResults: [
      {
        stepIndex: 1,
        stepName: 'NORMALIZE 换行规范化',
        outputPath: '/mock/out/orders.step1.normalize',
        summary: '换行已统一为 LF',
        elapsedMs: 700,
      },
      {
        stepIndex: 2,
        stepName: 'CLEAN 坏行分离',
        outputPath: '/mock/out/orders.step2.clean',
        summary: '已分离 1 条坏行',
        elapsedMs: 800,
      },
      {
        stepIndex: 3,
        stepName: 'GENERATE_CHK 生成清单',
        outputPath: '/mock/out/orders.csv.chk',
        summary: '生成清单',
        elapsedMs: 1000,
      },
    ],
  }
}

describe('RecipePanel (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('previews and executes the default recipe with task callbacks and report', async () => {
    mocks.pickLocalDirectory.mockResolvedValue('/mock/out')
    mocks.runRecipe.mockImplementation(
      (
        _taskId: string,
        _path: string,
        _outDir: string,
        _recipe: unknown,
        onProgress?: (progress: unknown) => void,
      ) => {
        onProgress?.({
          bytesProcessed: 1024,
          totalBytes: 1024,
          linesProcessed: 10,
          throughputMbS: 5,
          done: true,
        })
        return Promise.resolve(reportFixture())
      },
    )
    const props = baseProps()
    render(<RecipePanel {...props} />)

    expect(screen.getByText('一键多步自动处理')).toBeInTheDocument()
    expect(screen.getAllByText('清理文件头并统一换行（LF）').length).toBeGreaterThanOrEqual(1)
    expect(
      screen.getAllByText('分离正常行与异常行（.clean / .bad）').length,
    ).toBeGreaterThanOrEqual(1)
    expect(screen.getByText('输入文件')).toBeInTheDocument()
    expect(screen.getByText('清理文件头并统一换行')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /开始执行/ }))
    await waitFor(() => expect(mocks.runRecipe).toHaveBeenCalledTimes(1))

    expect(mocks.pickLocalDirectory).toHaveBeenCalledTimes(1)
    expect(mocks.runRecipe.mock.calls[0][0]).toBe('recipe-test')
    expect(mocks.runRecipe.mock.calls[0][1]).toBe('/tmp/orders.csv')
    expect(mocks.runRecipe.mock.calls[0][2]).toBe('/mock/out')
    expect(mocks.runRecipe.mock.calls[0][3]).toEqual({
      recipeVersion: 'ottok-recipe-v1',
      name: '标准入库清洗与出包',
      steps: [
        { kind: 'NORMALIZE', target_line_ending: 'LF', strip_utf8_bom: true },
        { kind: 'CLEAN', delimiter: ',', csv_quoted: true },
        {
          kind: 'GENERATE_CHK',
          schema_version: null,
          biz_date: null,
          batch_no: null,
          file_group_code: null,
          tenant_id: null,
        },
      ],
    })
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'recipe-test',
      '正在执行离线流水线：标准入库清洗与出包…',
      '/tmp/orders.csv',
    )
    expect(props.onTaskProgress).toHaveBeenCalledWith(
      'recipe-test',
      expect.objectContaining({ bytesProcessed: 1024, done: true }),
    )
    await waitFor(() =>
      expect(props.onNotify).toHaveBeenCalledWith('info', '流水线执行完成（共 3 步，耗时 2.50 s）'),
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('recipe-test', {
      status: 'success',
      summary: '流水线执行完成（共 3 步，耗时 2.50 s）',
      outputPath: '/mock/out/orders.csv.chk',
    })
    expect(screen.getByText('执行成功')).toBeInTheDocument()
    expect(screen.getByText('#1 NORMALIZE 换行规范化')).toBeInTheDocument()
    expect(screen.getByText('已分离 1 条坏行')).toBeInTheDocument()
  })

  it('switches presets, appends/removes steps and retains recipe when visiting cron tab', async () => {
    render(<RecipePanel {...baseProps()} />)

    fireEvent.click(screen.getByRole('button', { name: /旧编码转 UTF-8/ }))
    expect(screen.getByDisplayValue('老系统 GB18030 转码入库')).toBeInTheDocument()
    expect(screen.getAllByText('编码转换（自动/GB18030 → UTF-8）').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText('编码转换')).toBeInTheDocument()

    fireEvent.change(screen.getByLabelText('新增步骤类型'), {
      target: { value: 'COMPRESS_GZIP' },
    })
    fireEvent.click(screen.getByRole('button', { name: /追加步骤/ }))
    expect(screen.getAllByText('压缩为 .gz 文件').length).toBeGreaterThanOrEqual(1)
    expect(screen.getAllByLabelText('移除步骤')).toHaveLength(4)

    fireEvent.click(screen.getAllByLabelText('移除步骤')[3])
    expect(screen.getAllByLabelText('移除步骤')).toHaveLength(3)

    fireEvent.click(screen.getByRole('tab', { name: '定时推演' }))
    expect(screen.getByText('Cron 定时推演')).toBeInTheDocument()
    expect(screen.getByText('批处理时间窗口重叠检查')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('tab', { name: '自动流程' }))
    expect(screen.getByDisplayValue('老系统 GB18030 转码入库')).toBeInTheDocument()
    expect(screen.getAllByLabelText('移除步骤')).toHaveLength(3)
  })

  it('imports and exports recipe files and reports malformed imports', async () => {
    const props = baseProps()
    mocks.pickLocalFile.mockResolvedValue('/mock/pipeline.json')
    mocks.readTextFile
      .mockResolvedValueOnce(
        JSON.stringify({
          recipeVersion: 'ottok-recipe-v1',
          name: '导入流程',
          steps: [{ kind: 'NORMALIZE', target_line_ending: 'LF', strip_utf8_bom: true }],
        }),
      )
      .mockResolvedValueOnce(JSON.stringify({ name: '坏配方' }))
    mocks.pickSavePath.mockResolvedValue('/mock/out/pipeline.json')
    mocks.writeTextFile.mockResolvedValue(undefined)

    render(<RecipePanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /导入流程/ }))
    await waitFor(() =>
      expect(props.onNotify).toHaveBeenCalledWith('info', '已导入流水线配方：导入流程（1 步）'),
    )
    expect(screen.getByDisplayValue('导入流程')).toBeInTheDocument()
    expect(screen.getAllByLabelText('移除步骤')).toHaveLength(1)

    fireEvent.click(screen.getByRole('button', { name: /导入流程/ }))
    await waitFor(() =>
      expect(props.onNotify).toHaveBeenCalledWith('error', 'Recipe JSON 缺少 steps 数组'),
    )
    expect(screen.getByDisplayValue('导入流程')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /保存流程/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    const [target, content] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(target).toBe('/mock/out/pipeline.json')
    expect(JSON.parse(content)).toMatchObject({
      recipeVersion: 'ottok-recipe-v1',
      name: '导入流程',
      steps: [{ kind: 'NORMALIZE' }],
    })
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '已导出 Recipe 配方至：/mock/out/pipeline.json',
    )
  })

  it('clears previous recipe run report immediately when switching files', async () => {
    mocks.pickLocalDirectory.mockResolvedValueOnce('/mock/out')
    mocks.runRecipe.mockResolvedValueOnce(reportFixture())
    const props = baseProps()
    const { rerender } = render(<RecipePanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /开始执行/ }))
    await waitFor(() => expect(screen.getByText('执行成功')).toBeInTheDocument())

    rerender(<RecipePanel {...props} filePath="/tmp/other.csv" />)
    expect(screen.queryByText('执行成功')).not.toBeInTheDocument()
  })
})
