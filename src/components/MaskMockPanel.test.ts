import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import MaskMockPanel from './MaskMockPanel.vue'

const maskFileMock = vi.fn()
const pickSavePathMock = vi.fn()

vi.mock('@/lib/ipc', () => ({
  maskFile: (...args: unknown[]) => maskFileMock(...args),
  generateMockFile: vi.fn(),
  pickSavePath: (...args: unknown[]) => pickSavePathMock(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

describe('MaskMockPanel', () => {
  it('passes hasHeader=false when unchecked and warns when 0 cells masked', async () => {
    pickSavePathMock.mockResolvedValueOnce('/tmp/out.masked.csv')
    maskFileMock.mockResolvedValueOnce({
      outputPath: '/tmp/out.masked.csv',
      chkPath: null,
      totalLines: 2,
      maskedCells: 0,
      elapsedMs: 1,
    })

    const wrapper = mount(MaskMockPanel, {
      props: {
        filePath: '/tmp/no_header.csv',
        delimiter: ',',
        busy: false,
      },
    })

    // 取消勾选「首行为表头（跳过首行）」
    const headerCheckbox = wrapper
      .findAll('label')
      .find((l) => l.text().includes('首行为表头'))
      ?.find('input[type="checkbox"]')
    expect(headerCheckbox).toBeDefined()
    await headerCheckbox!.setValue(false)

    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始脱敏'))
    expect(runBtn).toBeDefined()
    await runBtn!.trigger('click')
    await flushPromises()

    expect(maskFileMock).toHaveBeenCalledTimes(1)
    const options = maskFileMock.mock.calls[0][2] as { hasHeader: boolean }
    expect(options.hasHeader).toBe(false)

    // 命中 0 单元格时必须触发 error 级别告警提示，避免静默漏脱敏
    const notifyEvents = wrapper.emitted('notify') ?? []
    expect(
      notifyEvents.some(
        (args) => args[0] === 'error' && String(args[1]).includes('命中 0 个单元格'),
      ),
    ).toBe(true)
  })
})
