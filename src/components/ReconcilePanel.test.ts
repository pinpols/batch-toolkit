import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import ReconcilePanel from './ReconcilePanel.vue'

const reconcileFilesMock = vi.fn()

vi.mock('@/lib/ipc', () => ({
  reconcileFiles: (...args: unknown[]) => reconcileFilesMock(...args),
  pickOpenFile: vi.fn(),
  pickSavePath: vi.fn(),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

describe('ReconcilePanel', () => {
  it('renders duplicate key warning badge when duplicate keys are reported', async () => {
    reconcileFilesMock.mockResolvedValueOnce({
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
    })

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
})
