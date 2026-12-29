import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import MaskMockPanel from './MaskMockPanel.vue'

const maskFileMock = vi.fn()
const pickSavePathMock = vi.fn()
const writeTextFileMock = vi.fn()

vi.mock('@/lib/ipc', () => ({
  maskFile: (...args: unknown[]) => maskFileMock(...args),
  generateMockFile: vi.fn(),
  pickSavePath: (...args: unknown[]) => pickSavePathMock(...args),
  writeTextFile: (...args: unknown[]) => writeTextFileMock(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

describe('MaskMockPanel', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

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

  it('exports audit report using immutable executed rules snapshot and clears maskReport on file switch', async () => {
    pickSavePathMock
      .mockResolvedValueOnce('/tmp/a.masked.csv')
      .mockResolvedValueOnce('/tmp/mask-audit.md')
    maskFileMock.mockResolvedValueOnce({
      outputPath: '/tmp/a.masked.csv',
      chkPath: '/tmp/a.masked.csv.chk',
      totalLines: 10,
      maskedCells: 27,
      elapsedMs: 3,
    })

    const wrapper = mount(MaskMockPanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        busy: false,
      },
    })

    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始脱敏'))!
    await runBtn.trigger('click')
    await flushPromises()

    // 脱敏完成后修改第一条规则策略为 REDACT，再导出审计报告：必须保留实际执行的 NAME 策略
    const firstSelect = wrapper.find('select')
    await firstSelect.setValue('REDACT')

    const auditBtn = wrapper.findAll('button').find((b) => b.text().includes('导出审计报告'))!
    await auditBtn.trigger('click')
    await flushPromises()

    expect(writeTextFileMock).toHaveBeenCalledTimes(1)
    const auditMd = writeTextFileMock.mock.calls[0][1] as string
    expect(auditMd).toContain('/tmp/a.csv')
    expect(auditMd).toContain('列 `2` → `NAME`')
    expect(auditMd).not.toContain('列 `2` → `REDACT`')

    // 切换文件后旧脱敏结果立即清空
    await wrapper.setProps({ filePath: '/tmp/b.csv' })
    expect(wrapper.text()).not.toContain('/tmp/a.masked.csv')
  })

  it('clears maskReport on same-path fileVersion bump and on failed rerun', async () => {
    pickSavePathMock
      .mockResolvedValueOnce('/tmp/a.masked.csv')
      .mockResolvedValueOnce('/tmp/a2.masked.csv')
      .mockResolvedValueOnce('/tmp/a3.masked.csv')
    maskFileMock
      .mockResolvedValueOnce({
        outputPath: '/tmp/a.masked.csv',
        chkPath: null,
        totalLines: 10,
        maskedCells: 20,
        elapsedMs: 3,
      })
      .mockResolvedValueOnce({
        outputPath: '/tmp/a2.masked.csv',
        chkPath: null,
        totalLines: 10,
        maskedCells: 30,
        elapsedMs: 3,
      })
      .mockRejectedValueOnce(new Error('脱敏写入失败'))

    const wrapper = mount(MaskMockPanel, {
      props: {
        filePath: '/tmp/a.csv',
        fileVersion: 1,
        delimiter: ',',
        busy: false,
      },
    })

    const runBtn = wrapper.findAll('button').find((b) => b.text().includes('开始脱敏'))!
    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('/tmp/a.masked.csv')

    // 同路径重开（fileVersion 递增）：旧脱敏结果必须清空
    await wrapper.setProps({ fileVersion: 2 })
    expect(wrapper.text()).not.toContain('/tmp/a.masked.csv')

    // 再次脱敏成功，随后同参数重跑失败：上一次结果必须立即清空
    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('/tmp/a2.masked.csv')

    await runBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('/tmp/a2.masked.csv')
  })
})
