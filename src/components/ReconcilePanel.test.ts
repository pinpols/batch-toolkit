import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import ReconcilePanel from './ReconcilePanel.vue'

const reconcileFilesMock = vi.fn()
const pickLocalFileMock = vi.fn()
const pickSavePathMock = vi.fn()
const writeTextFileMock = vi.fn()

vi.mock('@/lib/ipc', () => ({
  reconcileFiles: (...args: unknown[]) => reconcileFilesMock(...args),
  pickLocalFile: (...args: unknown[]) => pickLocalFileMock(...args),
  pickSavePath: (...args: unknown[]) => pickSavePathMock(...args),
  writeTextFile: (...args: unknown[]) => writeTextFileMock(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

function makeReport(overrides: Record<string, unknown> = {}) {
  return {
    leftFile: '/tmp/a.csv',
    rightFile: '/tmp/b.csv',
    leftRecords: 2,
    rightRecords: 2,
    matchedCount: 1,
    leftOnlyCount: 0,
    rightOnlyCount: 0,
    mismatchCount: 1,
    duplicateLeftKeys: 1,
    duplicateRightKeys: 1,
    identical: false,
    keyLimitReached: false,
    elapsedMs: 2,
    exportedPath: null,
    diffs: [
      {
        kind: 'VALUE_MISMATCH',
        key: '1',
        leftLine: 2,
        rightLine: 3,
        detail: '同主键但字段内容不一致',
      },
    ],
    ...overrides,
  }
}

describe('ReconcilePanel', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('renders duplicate key warning badge when duplicate keys are reported', async () => {
    reconcileFilesMock.mockResolvedValueOnce(makeReport())

    const wrapper = mount(ReconcilePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        busy: false,
      },
    })

    // 填入右侧文件路径并触发对账
    const rightInput = wrapper.find('input[placeholder*="右侧"]')
    await rightInput.setValue('/tmp/b.csv')

    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始对比'))
    expect(runBtn).toBeDefined()
    await runBtn!.trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('重复主键：左 1 / 右 1')
    expect(wrapper.text()).toContain('内容不一致')
  })

  it('immediately invalidates report when left/right paths or parameters change and blocks stale export', async () => {
    reconcileFilesMock.mockResolvedValue(makeReport())

    const wrapper = mount(ReconcilePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        busy: false,
      },
    })

    const rightInput = wrapper.find('input[placeholder*="右侧"]')
    await rightInput.setValue('/tmp/b.csv')

    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始对比'))!
    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('对账结果汇总')

    // 修改主键列：旧报告与导出按钮必须立即消失
    const keyInput = wrapper.find('input[placeholder*="留空按整行对比"]')
    await keyInput.setValue('1,2')
    expect(wrapper.text()).not.toContain('对账结果汇总')
    expect(wrapper.findAll('button').some((b) => b.text().includes('导出报告'))).toBe(false)

    // 重新对账生成新报告，在导出保存对话框打开期间切换左侧文件 -> 禁止写出旧报告
    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('对账结果汇总')

    let resolveSave!: (p: string | null) => void
    pickSavePathMock.mockReturnValueOnce(
      new Promise<string | null>((resolve) => {
        resolveSave = resolve
      }),
    )
    const exportBtn = wrapper.findAll('button').find((b) => b.text().includes('导出报告'))!
    const exportPromise = exportBtn.trigger('click')

    // 对话框打开期间左侧文件变更
    await wrapper.setProps({ filePath: '/tmp/c.csv' })
    resolveSave('/tmp/stale-report.md')
    await exportPromise
    await flushPromises()

    expect(writeTextFileMock).not.toHaveBeenCalled()
  })

  it('blocks stale async reconcile response from writing back after inputs change', async () => {
    let resolveSlow!: (v: unknown) => void
    reconcileFilesMock.mockReturnValueOnce(
      new Promise((resolve) => {
        resolveSlow = resolve
      }),
    )

    const wrapper = mount(ReconcilePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        busy: false,
      },
    })

    const rightInput = wrapper.find('input[placeholder*="右侧"]')
    await rightInput.setValue('/tmp/b.csv')
    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始对比'))!
    await runBtn.trigger('click')

    // 对账执行期间修改右侧对比文件
    await rightInput.setValue('/tmp/other.csv')

    // 旧请求此时返回，绝不能回写旧报告
    resolveSlow(
      makeReport({
        diffs: [
          { kind: 'LEFT_ONLY', key: 'STALE_KEY', leftLine: 1, rightLine: null, detail: 'stale' },
        ],
      }),
    )
    await flushPromises()

    expect(wrapper.text()).not.toContain('STALE_KEY')
    expect(wrapper.text()).not.toContain('对账结果汇总')
  })

  it('emits explicit error outcome on taskEnd when reconcile fails after inputs change', async () => {
    let rejectSlow!: (err: Error) => void
    reconcileFilesMock.mockReturnValueOnce(
      new Promise((_resolve, reject) => {
        rejectSlow = reject
      }),
    )

    const wrapper = mount(ReconcilePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        busy: false,
      },
    })

    const rightInput = wrapper.find('input[placeholder*="右侧"]')
    await rightInput.setValue('/tmp/b.csv')
    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始对比'))!
    await runBtn.trigger('click')

    await wrapper.setProps({ filePath: '/tmp/c.csv' })
    rejectSlow(new Error('对账被用户取消'))
    await flushPromises()

    expect(wrapper.emitted('notify')).toBeUndefined()
    expect(wrapper.emitted('taskEnd')).toEqual([
      ['reconcile-test', { status: 'cancelled', message: '对账被用户取消' }],
    ])
  })

  it('invalidates previous reconcile report immediately when re-running fails on the same inputs', async () => {
    let resolveSave!: (p: string | null) => void
    pickSavePathMock.mockReturnValueOnce(
      new Promise<string | null>((resolve) => {
        resolveSave = resolve
      }),
    )
    reconcileFilesMock
      .mockResolvedValueOnce(makeReport())
      .mockRejectedValueOnce(new Error('文件读取失败'))

    const wrapper = mount(ReconcilePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        busy: false,
      },
    })

    const rightInput = wrapper.find('input[placeholder*="右侧"]')
    await rightInput.setValue('/tmp/b.csv')
    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始对比'))!
    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('对账结果汇总')

    // 先打开第一次报告导出弹窗，再发起第二次同参数对账并失败：旧报告必须立即消失且禁止导出
    const exportBtn = wrapper.findAll('button').find((b) => b.text().includes('导出报告'))!
    const exportPromise = exportBtn.trigger('click')
    await runBtn.trigger('click')
    await flushPromises()

    expect(wrapper.text()).not.toContain('对账结果汇总')
    expect(wrapper.findAll('button').some((b) => b.text().includes('导出报告'))).toBe(false)

    resolveSave('/tmp/stale-after-failed-rerun.md')
    await exportPromise
    await flushPromises()
    expect(writeTextFileMock).not.toHaveBeenCalled()
  })

  it('invalidates previous reconcile report when re-picking the exact same right file path', async () => {
    let resolveSave!: (p: string | null) => void
    pickSavePathMock.mockReturnValueOnce(
      new Promise<string | null>((resolve) => {
        resolveSave = resolve
      }),
    )
    pickLocalFileMock.mockResolvedValueOnce('/tmp/b.csv')
    reconcileFilesMock.mockResolvedValueOnce(makeReport())

    const wrapper = mount(ReconcilePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        busy: false,
      },
    })

    const rightInput = wrapper.find('input[placeholder*="右侧"]')
    await rightInput.setValue('/tmp/b.csv')
    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始对比'))!
    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('对账结果汇总')

    // 打开导出弹窗后，重新选择同路径 /tmp/b.csv：旧报告必须立即失效且取消导出
    const exportBtn = wrapper.findAll('button').find((b) => b.text().includes('导出报告'))!
    const exportPromise = exportBtn.trigger('click')
    const pickBtn = wrapper.findAll('button').find((b) => b.text().trim() === '选择')!
    await pickBtn.trigger('click')
    await flushPromises()

    expect(wrapper.text()).not.toContain('对账结果汇总')
    resolveSave('/tmp/stale-same-right-path.md')
    await exportPromise
    await flushPromises()
    expect(writeTextFileMock).not.toHaveBeenCalled()
  })
})
