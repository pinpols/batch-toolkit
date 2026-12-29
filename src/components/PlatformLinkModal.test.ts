import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mockListTenants = vi.fn()
const mockSwitchTenant = vi.fn()
const mockListTemplates = vi.fn()
const mockListUploadTargets = vi.fn()
const mockLoadPassword = vi.fn()
const mockUploadChunked = vi.fn()

vi.mock('@/lib/ipc', () => ({
  createTaskId: () => 't-1',
  pickSavePath: vi.fn(),
  platformDownloadErrors: vi.fn(),
  platformListUploadTargets: (...args: unknown[]) => mockListUploadTargets(...args),
  platformLogin: vi.fn(),
  platformLogout: vi.fn(),
  platformTemplateToSchema: vi.fn(),
  platformUploadChunked: (...args: unknown[]) => mockUploadChunked(...args),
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

describe('PlatformLinkModal (Q20 + legacy hardening)', () => {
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

  it('tenantId 为空时顶部连接徽章仅展示用户名，绝不显示 admin @ null', async () => {
    const wrapper = mount(PlatformLinkModal, {
      props: {
        open: true,
        status: {
          connected: true,
          baseUrl: 'http://localhost:18080',
          username: 'admin',
          tenantId: null,
          authorities: ['ROLE_TENANT_USER'],
        },
        currentFilePath: '',
      },
    })
    await flushPromises()

    expect(wrapper.text()).toContain('admin')
    expect(wrapper.text()).not.toContain('null')
  })

  it('DeepLink 与 open 同时触发时仅读取一次钥匙串，且保留凭据隔离与乱序响应保护', async () => {
    window.localStorage.setItem('ottok.platformBaseUrl', 'http://old-server:18080')
    window.localStorage.setItem('ottok.platformUsername', 'admin')

    let resolveServerA!: (v: string | null) => void
    mockLoadPassword.mockImplementation((url: string) => {
      if (url === 'http://server-a:18080') {
        return new Promise<string | null>((resolve) => {
          resolveServerA = resolve
        })
      }
      if (url === 'http://server-b:18080') return Promise.resolve('SECRET_B')
      return Promise.resolve('OLD_SECRET')
    })

    const wrapper = mount(PlatformLinkModal, {
      props: {
        open: false,
        status: {
          connected: false,
          baseUrl: null,
          username: null,
          tenantId: null,
          authorities: [],
        },
        currentFilePath: '',
        deepLink: null,
      },
    })

    // 同一帧同时设置 deepLink（新服务器）与 open=true：钥匙串只应读取 1 次！
    await wrapper.setProps({
      open: true,
      deepLink: {
        action: 'upload',
        server: 'http://server-a:18080',
        channelCode: 'CH_01',
        fileId: null,
        templateCode: null,
      },
    })
    await flushPromises()

    expect(mockLoadPassword).toHaveBeenCalledTimes(1)
    expect(mockLoadPassword).toHaveBeenCalledWith('http://server-a:18080', 'admin')

    // server-a 尚未返回时又来一条指向 server-b 的深链
    await wrapper.setProps({
      deepLink: {
        action: 'upload',
        server: 'http://server-b:18080',
        channelCode: 'CH_02',
        fileId: null,
        templateCode: null,
      },
    })
    await flushPromises()

    expect(mockLoadPassword).toHaveBeenCalledTimes(2)
    expect(mockLoadPassword).toHaveBeenLastCalledWith('http://server-b:18080', 'admin')

    const pwdInput = wrapper.find('input[type="password"]')
    expect((pwdInput.element as HTMLInputElement).value).toBe('SECRET_B')

    // server-a 的旧异步响应乱序返回，绝不能覆盖 server-b 的密码
    resolveServerA('STALE_SECRET_A')
    await flushPromises()
    expect((pwdInput.element as HTMLInputElement).value).toBe('SECRET_B')
  })

  it('平台上传进行中（uploading=true）时禁用上传按钮，阻止并发串号上传', async () => {
    mockListTemplates.mockResolvedValue({
      items: [],
      total: 0,
      pageNo: 1,
      pageSize: 15,
      hasMore: false,
    })
    mockListUploadTargets.mockResolvedValue([
      [],
      [{ id: 1, channelCode: 'CH_01', channelName: '默认通道' }],
    ])

    const wrapper = mount(PlatformLinkModal, {
      props: {
        open: true,
        uploading: true,
        status: {
          connected: true,
          baseUrl: 'http://localhost:18080',
          username: 'admin',
          tenantId: 'ta',
          authorities: ['ROLE_ADMIN'],
        },
        currentFilePath: '/tmp/data.csv',
      },
    })
    await flushPromises()

    const uploadTab = wrapper.findAll('button').find((b) => b.text().includes('分片直投'))!
    await uploadTab.trigger('click')

    const startBtn = wrapper.findAll('button').find((b) => b.text().includes('流式分片直投'))!
    expect(startBtn.attributes('disabled')).toBeDefined()
    await startBtn.trigger('click')
    expect(mockUploadChunked).not.toHaveBeenCalled()
  })
})
