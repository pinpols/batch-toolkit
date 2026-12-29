import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockPickLocalDirectory = vi.fn()
const mockPreviewBatchRename = vi.fn()
const mockExecuteBatchRename = vi.fn()
const mockUndoBatchRename = vi.fn()
const mockGetLastRenameJournal = vi.fn()

vi.mock('@/lib/ipc', () => ({
  pickLocalDirectory: (...args: unknown[]) => mockPickLocalDirectory(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  previewBatchRename: (...args: unknown[]) => mockPreviewBatchRename(...args),
  executeBatchRename: (...args: unknown[]) => mockExecuteBatchRename(...args),
  undoBatchRename: (...args: unknown[]) => mockUndoBatchRename(...args),
  getLastRenameJournal: (...args: unknown[]) => mockGetLastRenameJournal(...args),
}))

import BatchRenamePanel from '@/components/BatchRenamePanel.vue'

describe('BatchRenamePanel', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.clearAllMocks()
    mockGetLastRenameJournal.mockResolvedValue([])
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('immediately invalidates preview when rules change and blocks executing unpreviewed rules', async () => {
    mockPreviewBatchRename
      .mockResolvedValueOnce({
        directory: '/tmp/batch',
        totalFiles: 1,
        changedFiles: 1,
        conflictCount: 0,
        items: [
          {
            oldPath: '/tmp/batch/a.csv',
            oldName: 'a.csv',
            newPath: '/tmp/batch/PRE_a.csv',
            newName: 'PRE_a.csv',
            changed: true,
            conflict: null,
          },
        ],
      })
      .mockResolvedValueOnce({
        directory: '/tmp/batch',
        totalFiles: 1,
        changedFiles: 1,
        conflictCount: 0,
        items: [
          {
            oldPath: '/tmp/batch/a.csv',
            oldName: 'a.csv',
            newPath: '/tmp/batch/NEW_a.csv',
            newName: 'NEW_a.csv',
            changed: true,
            conflict: null,
          },
        ],
      })
      .mockResolvedValueOnce({
        directory: '/tmp/batch',
        totalFiles: 1,
        changedFiles: 0,
        conflictCount: 0,
        items: [],
      })

    mockExecuteBatchRename.mockResolvedValueOnce({
      renamedCount: 1,
      skippedCount: 0,
      journal: [],
    })

    const wrapper = mount(BatchRenamePanel, {
      props: { droppedDir: '/tmp/batch' },
    })
    await flushPromises()

    const execBtn = () => wrapper.findAll('button').find((b) => b.text().includes('执行重命名'))!
    expect(execBtn().attributes('disabled')).toBeUndefined()
    expect(wrapper.text()).toContain('PRE_a.csv')

    // 修改前缀规则：防抖窗口内旧预览必须立即失效，禁止执行未确认规则
    const prefixInput = wrapper
      .findAll('label')
      .find((l) => l.text().includes('前缀'))!
      .find('input')
    await prefixInput.setValue('NEW_')

    expect(wrapper.text()).not.toContain('PRE_a.csv')
    expect(execBtn().attributes('disabled')).toBeDefined()

    await execBtn().trigger('click')
    expect(mockExecuteBatchRename).not.toHaveBeenCalled()

    // 等待防抖刷新完成并生成匹配的新预览后才允许执行，且执行使用已确认快照
    vi.advanceTimersByTime(300)
    await flushPromises()

    expect(wrapper.text()).toContain('NEW_a.csv')
    expect(execBtn().attributes('disabled')).toBeUndefined()

    await execBtn().trigger('click')
    await flushPromises()
    expect(mockExecuteBatchRename).toHaveBeenCalledTimes(1)
    expect(mockExecuteBatchRename).toHaveBeenCalledWith(
      '/tmp/batch',
      expect.objectContaining({ prefix: 'NEW_' }),
    )
  })

  it('ignores stale async preview response for outdated rules and keeps execution blocked when latest preview fails', async () => {
    let resolveSlow!: (v: unknown) => void
    mockPreviewBatchRename
      .mockReturnValueOnce(
        new Promise((resolve) => {
          resolveSlow = resolve
        }),
      )
      .mockRejectedValueOnce(new Error('非法正则表达式'))

    const wrapper = mount(BatchRenamePanel, {
      props: { droppedDir: '/tmp/batch' },
    })

    const findInput = wrapper
      .findAll('label')
      .find((l) => l.text().includes('查找文本'))!
      .find('input')
    await findInput.setValue('[unclosed')
    vi.advanceTimersByTime(300)
    await flushPromises()

    // 较慢的旧规则预览此时返回，绝不能覆盖已失效状态
    resolveSlow({
      directory: '/tmp/batch',
      totalFiles: 1,
      changedFiles: 1,
      conflictCount: 0,
      items: [
        {
          oldPath: '/tmp/batch/a.csv',
          oldName: 'a.csv',
          newPath: '/tmp/batch/STALE_a.csv',
          newName: 'STALE_a.csv',
          changed: true,
          conflict: null,
        },
      ],
    })
    await flushPromises()

    const execBtn = wrapper.findAll('button').find((b) => b.text().includes('执行重命名'))!
    expect(wrapper.text()).not.toContain('STALE_a.csv')
    expect(execBtn.attributes('disabled')).toBeDefined()
  })
})
