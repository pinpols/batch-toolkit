import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mockListTenants = vi.fn()
const mockSwitchTenant = vi.fn()
const mockListTemplates = vi.fn()
const mockListUploadTargets = vi.fn()
const mockLoadPassword = vi.fn()

vi.mock('@/lib/ipc', () => ({
  createTaskId: () => 't-1',
  pickSavePath: vi.fn(),
  platformDownloadErrors: vi.fn(),
  platformListUploadTargets: (...args: unknown[]) => mockListUploadTargets(...args),
  platformLogin: vi.fn(),
  platformLogout: vi.fn(),
  platformTemplateToSchema: vi.fn(),
  platformUploadChunked: vi.fn(),
  writeTextFile: vi.fn(),
}))

vi.mock('@/lib/ipcOps', () => ({
  platformListTenants: (...args: unknown[]) => mockListTenants(...args),
  platformSwitchTenant: (...args: unknown[]) => mockSwitchTenant(...args),
  platformListTemplates: (...args: unknown[]) => mockListTemplates(...args),
  platformLoadSavedPassword: (...args: unknown[]) => mockLoadPassword(...args),
  platformSavePassword: vi.fn(),
  platformDeleteSavedPassword: vi.fn(),
  platformCancelMfa: vi.fn(),
  platformVerifyMfa: vi.fn(),
}))

import PlatformLinkModal from './PlatformLinkModal.vue'

describe('PlatformLinkModal (Q20)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    vi.clearAllMocks()
    mockLoadPassword.mockResolvedValue(null)
    mockListTenants.mockResolvedValue([
      { tenantId: 'ta', tenantName: 'Tenant A', status: 'ACTIVE' },
      { tenantId: 'tb', tenantName: 'Tenant B', status: 'ACTIVE' },
    ])
    mockListUploadTargets.mockResolvedValue([[], []])
  })

  it('切换租户失败时立即清空旧租户模板列表，绝不残留旧数据', async () => {
    mockListTemplates
      .mockResolvedValueOnce({
        items: [
          {
            id: 1,
            tenantId: 'ta',
            templateCode: 'TA_TPL',
            templateName: '租户A模板',
            fileFormatType: 'DELIMITED',
            delimiter: ',',
            charset: 'UTF-8',
            headerRows: 1,
            fieldMappings: null,
            description: null,
          },
        ],
        total: 1,
        pageNo: 1,
        pageSize: 15,
        hasMore: false,
      })
      .mockRejectedValueOnce(new Error('租户 B 模板拉取失败'))

    mockSwitchTenant.mockResolvedValue({
      connected: true,
      baseUrl: 'http://localhost:18080',
      username: 'admin',
      tenantId: 'tb',
      authorities: ['ROLE_ADMIN'],
    })

    const wrapper = mount(PlatformLinkModal, {
      props: {
        open: false,
        status: {
          connected: true,
          baseUrl: 'http://localhost:18080',
          username: 'admin',
          tenantId: 'ta',
          authorities: ['ROLE_ADMIN'],
        },
        currentFilePath: '',
      },
    })

    await wrapper.setProps({ open: true })
    await flushPromises()
    expect(wrapper.text()).toContain('租户A模板')

    // 切换到租户 B，模拟刷新接口报错
    const select = wrapper.find('select[aria-label="切换目标租户"]')
    await select.setValue('tb')
    await flushPromises()

    // 旧租户 A 的模板必须已清空，且弹窗内显示错误提示
    expect(wrapper.text()).not.toContain('租户A模板')
    expect(wrapper.text()).toContain('租户 B 模板拉取失败')
  })

  it('切换租户时清空错误排障 fileId 与续传 fileId，避免跨租户串用文件 ID', async () => {
    mockListTemplates.mockResolvedValue({
      items: [],
      total: 0,
      pageNo: 1,
      pageSize: 15,
      hasMore: false,
    })
    mockSwitchTenant.mockResolvedValue({
      connected: true,
      baseUrl: 'http://localhost:18080',
      username: 'admin',
      tenantId: 'tb',
      authorities: ['ROLE_ADMIN'],
    })

    const wrapper = mount(PlatformLinkModal, {
      props: {
        open: false,
        status: {
          connected: true,
          baseUrl: 'http://localhost:18080',
          username: 'admin',
          tenantId: 'ta',
          authorities: ['ROLE_ADMIN'],
        },
        currentFilePath: '/tmp/sample.csv',
      },
    })

    await wrapper.setProps({ open: true })
    await flushPromises()

    // 切到“错误排障”标签并填入租户 A 的 fileId
    const errorTab = wrapper.findAll('button').find((b) => b.text().includes('错误排障'))
    expect(errorTab).toBeTruthy()
    await errorTab!.trigger('click')
    const fileIdInput = wrapper.find('input[placeholder="例如 1024"]')
    await fileIdInput.setValue('9988')
    expect((fileIdInput.element as HTMLInputElement).value).toBe('9988')

    // 切换到租户 B
    const select = wrapper.find('select[aria-label="切换目标租户"]')
    await select.setValue('tb')
    await flushPromises()

    // 租户 B 下原错误文件 ID 必须已清空
    expect((fileIdInput.element as HTMLInputElement).value).toBe('')
  })
})
