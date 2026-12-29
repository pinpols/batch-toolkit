import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mockVerifyChk = vi.fn()
const mockGenerateChk = vi.fn()

vi.mock('@/lib/ipc', () => ({
  createTaskId: (prefix: string) => `${prefix}-test`,
  generateChk: (...args: unknown[]) => mockGenerateChk(...args),
  pickLocalDirectory: vi.fn(),
  pickSavePath: vi.fn(),
  verifyChk: (...args: unknown[]) => mockVerifyChk(...args),
  verifyDirectoryChk: vi.fn(),
  writeTextFile: vi.fn(),
}))

import SidecarPanel from '@/components/SidecarPanel.vue'

describe('SidecarPanel', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('clears verifyResult on file switch/clear and blocks stale async verification writeback', async () => {
    let resolveSlow!: (v: unknown) => void
    mockVerifyChk.mockReturnValueOnce(
      new Promise((resolve) => {
        resolveSlow = resolve
      }),
    )

    const wrapper = mount(SidecarPanel, {
      props: {
        filePath: '/tmp/a.csv',
        busy: false,
      },
    })

    const verifyBtn = wrapper.findAll('button').find((b) => b.text().includes('核验 .chk'))!
    await verifyBtn.trigger('click')

    // 验签在途时切换文件
    await wrapper.setProps({ filePath: '/tmp/b.csv' })

    // 旧文件 A 的验签结果返回，不得展示在文件 B 视图中
    resolveSlow({
      valid: true,
      chkPath: '/tmp/a.csv.chk',
      expected: {
        schemaVersion: 'file-sidecar-manifest-v1',
        fileName: 'a.csv',
        sizeBytes: 10,
        checksumType: 'SHA-256',
        checksumValue: 'aaa',
        checksumScope: 'DATA_FILE',
      },
      actual: {
        schemaVersion: 'file-sidecar-manifest-v1',
        fileName: 'a.csv',
        sizeBytes: 10,
        checksumType: 'SHA-256',
        checksumValue: 'aaa',
        checksumScope: 'DATA_FILE',
      },
      mismatches: [],
    })
    await flushPromises()

    expect(wrapper.text()).not.toContain('/tmp/a.csv.chk')
    expect(wrapper.text()).not.toContain('校验通过')
  })

  it('clears verifyResult on same-path fileVersion bump and on failed rerun', async () => {
    const validRes = {
      valid: true,
      chkPath: '/tmp/a.csv.chk',
      expected: {
        schemaVersion: 'file-sidecar-manifest-v1',
        fileName: 'a.csv',
        sizeBytes: 10,
        checksumType: 'SHA-256',
        checksumValue: 'aaa',
        checksumScope: 'DATA_FILE',
      },
      actual: {
        schemaVersion: 'file-sidecar-manifest-v1',
        fileName: 'a.csv',
        sizeBytes: 10,
        checksumType: 'SHA-256',
        checksumValue: 'aaa',
        checksumScope: 'DATA_FILE',
      },
      mismatches: [],
    }
    mockVerifyChk
      .mockResolvedValueOnce(validRes)
      .mockResolvedValueOnce(validRes)
      .mockRejectedValueOnce(new Error('文件不可读'))

    const wrapper = mount(SidecarPanel, {
      props: {
        filePath: '/tmp/a.csv',
        fileVersion: 1,
        busy: false,
      },
    })

    const verifyBtn = wrapper.findAll('button').find((b) => b.text().includes('核验 .chk'))!
    await verifyBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('校验通过')

    // 同路径 fileVersion 递增：旧验签结果必须清空
    await wrapper.setProps({ fileVersion: 2 })
    expect(wrapper.text()).not.toContain('校验通过')

    // 再次验签成功后重跑失败：旧验签结果必须立即清空
    await verifyBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('校验通过')

    await verifyBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('校验通过')
  })
})
