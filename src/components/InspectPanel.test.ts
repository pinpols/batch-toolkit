import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { FileSniffResult } from '@/types/toolkit'

const mockInspectFile = vi.fn()

vi.mock('@/lib/ipc', () => ({
  createTaskId: (prefix: string) => `${prefix}-test`,
  inspectFile: (...args: unknown[]) => mockInspectFile(...args),
  inspectGzip: vi.fn(),
  inspectJsonl: vi.fn(),
  pickSavePath: vi.fn(),
  validateRules: vi.fn(),
  writeTextFile: vi.fn(),
}))

import InspectPanel from '@/components/InspectPanel.vue'

function makeSniff(fileName: string, byteSize = 1024, isChkFile = false): FileSniffResult {
  return {
    fileName,
    byteSize,
    isChkFile,
    pairedChkPath: null,
    pairedDataPath: null,
    hasUtf8Bom: false,
    lineEnding: 'LF',
    suggestedDelimiter: ',',
    suggestedFixedByteWidth: null,
    estimatedColumns: 3,
    sampleLines: 10,
  }
}

function makeReport(fileName: string) {
  return {
    fileName,
    byteSize: 1024,
    lineCount: 10,
    blankLines: 0,
    sha256: 'abc123',
    hasUtf8Bom: false,
    lineEnding: 'LF' as const,
    invalidUtf8Lines: 0,
    formatMismatchLines: 0,
    expectedColumns: 3,
    elapsedMs: 5,
    throughputMbS: 10,
    issues: [],
    healthy: true,
  }
}

describe('InspectPanel', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('queues latest small file while busy and auto-inspects it once when idle without duplicate scans', async () => {
    mockInspectFile.mockResolvedValue(makeReport('c.csv'))

    const wrapper = mount(InspectPanel, {
      props: {
        filePath: '/tmp/a.csv',
        sniff: makeSniff('a.csv', 50 * 1024 * 1024),
        busy: true,
      },
    })
    await flushPromises()
    expect(mockInspectFile).not.toHaveBeenCalled()

    // 忙碌期间连续切换两个小文件：仅保留最新文件 c.csv
    await wrapper.setProps({ filePath: '/tmp/b.csv', sniff: makeSniff('b.csv', 2048), busy: true })
    await wrapper.setProps({ filePath: '/tmp/c.csv', sniff: makeSniff('c.csv', 4096), busy: true })
    await flushPromises()
    expect(mockInspectFile).not.toHaveBeenCalled()

    // 任务空闲后自动补跑最新小文件 c.csv，且只扫描一次
    await wrapper.setProps({ busy: false })
    await flushPromises()
    expect(mockInspectFile).toHaveBeenCalledTimes(1)
    expect(mockInspectFile.mock.calls[0][1]).toBe('/tmp/c.csv')

    // 后续再次经历 busy true -> false 不得重复自动扫描同一文件
    await wrapper.setProps({ busy: true })
    await wrapper.setProps({ busy: false })
    await flushPromises()
    expect(mockInspectFile).toHaveBeenCalledTimes(1)
  })

  it('cancels queued auto-inspect if switched to a large file before idle and blocks stale report writeback', async () => {
    let resolveSlow!: (v: unknown) => void
    mockInspectFile.mockReturnValueOnce(
      new Promise((resolve) => {
        resolveSlow = resolve
      }),
    )

    const wrapper = mount(InspectPanel, {
      props: {
        filePath: '/tmp/small-a.csv',
        sniff: makeSniff('small-a.csv', 1024),
        busy: false,
      },
    })
    expect(mockInspectFile).toHaveBeenCalledTimes(1)

    // 模拟扫描进行中（busy=true）切换小文件 B，再切换大文件 D（>20MB）
    await wrapper.setProps({
      filePath: '/tmp/small-b.csv',
      sniff: makeSniff('small-b.csv', 2048),
      busy: true,
    })
    await wrapper.setProps({
      filePath: '/tmp/large-d.csv',
      sniff: makeSniff('large-d.csv', 30 * 1024 * 1024),
      busy: true,
    })

    // 旧文件 small-a 的扫描结果此时返回，绝不能回写到 large-d 视图
    resolveSlow({ ...makeReport('small-a.csv'), sha256: 'STALE_SHA_FROM_A' })
    await wrapper.setProps({ busy: false })
    await flushPromises()

    expect(mockInspectFile).toHaveBeenCalledTimes(1)
    expect(wrapper.text()).not.toContain('STALE_SHA_FROM_A')
  })

  it('emits explicit error outcome on taskEnd when in-flight inspect fails after switching files', async () => {
    let rejectSlow!: (err: Error) => void
    mockInspectFile.mockReturnValueOnce(
      new Promise((_resolve, reject) => {
        rejectSlow = reject
      }),
    )

    const wrapper = mount(InspectPanel, {
      props: {
        filePath: '/tmp/a.csv',
        sniff: makeSniff('a.csv', 1024),
        busy: false,
      },
    })
    await wrapper.setProps({
      filePath: '/tmp/b.csv',
      sniff: makeSniff('b.csv', 30 * 1024 * 1024),
      busy: true,
    })

    rejectSlow(new Error('IO 权限不足'))
    await flushPromises()

    // 过期错误不弹 UI 提示，但 taskEnd 必须显式透传 error 终态供历史记录落盘
    expect(wrapper.emitted('notify')).toBeUndefined()
    expect(wrapper.emitted('taskEnd')).toEqual([
      ['inspect-test', { status: 'error', message: 'IO 权限不足' }],
    ])
  })

  it('clears previous inspect report immediately when re-running fails on the same file', async () => {
    mockInspectFile
      .mockResolvedValueOnce(makeReport('a.csv'))
      .mockRejectedValueOnce(new Error('磁盘读取失败'))

    const wrapper = mount(InspectPanel, {
      props: {
        filePath: '/tmp/a.csv',
        fileVersion: 1,
        sniff: makeSniff('a.csv', 30 * 1024 * 1024),
        busy: false,
      },
    })

    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始预检'))!
    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('SHA-256: abc123')

    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('SHA-256: abc123')
    expect(wrapper.findAll('button').some((b) => b.text().includes('导出 MD'))).toBe(false)
  })
})
