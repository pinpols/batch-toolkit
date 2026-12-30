import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { useState } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import {
  PlatformLinkModal,
  type PlatformLinkModalProps,
} from '@/features/platform/PlatformLinkModal'
import type {
  PlatformFileTemplatePage,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
  PlatformTenantSummary,
} from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  listTenants: vi.fn(),
  switchTenant: vi.fn(),
  listTemplates: vi.fn(),
  listUploadTargets: vi.fn(),
  loadPassword: vi.fn(),
  savePassword: vi.fn(),
  deletePassword: vi.fn(),
  cancelMfa: vi.fn(),
  verifyMfa: vi.fn(),
  platformLogin: vi.fn(),
  platformLogout: vi.fn(),
  platformTemplateToSchema: vi.fn(),
  platformUploadChunked: vi.fn(),
  platformDownloadErrors: vi.fn(),
  pickSavePath: vi.fn(),
  writeTextFile: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  createTaskId: (prefix: string) => `${prefix}-test`,
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  platformDownloadErrors: (...args: unknown[]) => mocks.platformDownloadErrors(...args),
  platformListUploadTargets: (...args: unknown[]) => mocks.listUploadTargets(...args),
  platformLogin: (...args: unknown[]) => mocks.platformLogin(...args),
  platformLogout: (...args: unknown[]) => mocks.platformLogout(...args),
  platformTemplateToSchema: (...args: unknown[]) => mocks.platformTemplateToSchema(...args),
  platformUploadChunked: (...args: unknown[]) => mocks.platformUploadChunked(...args),
  writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  platformListTenants: (...args: unknown[]) => mocks.listTenants(...args),
  platformSwitchTenant: (...args: unknown[]) => mocks.switchTenant(...args),
  platformListTemplates: (...args: unknown[]) => mocks.listTemplates(...args),
  platformLoadSavedPassword: (...args: unknown[]) => mocks.loadPassword(...args),
  platformSavePassword: (...args: unknown[]) => mocks.savePassword(...args),
  platformDeleteSavedPassword: (...args: unknown[]) => mocks.deletePassword(...args),
  platformCancelMfa: (...args: unknown[]) => mocks.cancelMfa(...args),
  platformVerifyMfa: (...args: unknown[]) => mocks.verifyMfa(...args),
}))

function connectedStatus(tenantId = 'ta', username = 'admin'): PlatformSessionStatus {
  return {
    connected: true,
    baseUrl: 'http://localhost:18080',
    username,
    tenantId,
    authorities: ['ROLE_ADMIN'],
  }
}

function templateFixture(
  overrides: Partial<PlatformFileTemplateSummary> = {},
): PlatformFileTemplateSummary {
  return {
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
    ...overrides,
  }
}

function pageFixture(
  items: PlatformFileTemplateSummary[],
  overrides: Partial<PlatformFileTemplatePage> = {},
): PlatformFileTemplatePage {
  return {
    items,
    total: items.length,
    pageNo: 1,
    pageSize: 15,
    hasMore: false,
    ...overrides,
  }
}

const tenantsFixture: PlatformTenantSummary[] = [
  { tenantId: 'ta', tenantName: 'Tenant A', status: 'ACTIVE' },
  { tenantId: 'tb', tenantName: 'Tenant B', status: 'ACTIVE' },
]

function baseProps(overrides: Partial<PlatformLinkModalProps> = {}): PlatformLinkModalProps {
  return {
    open: true,
    status: connectedStatus(),
    currentFilePath: '',
    deepLink: null,
    onClose: vi.fn(),
    onStatusChange: vi.fn(),
    onOpenLocalFile: vi.fn(),
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
}

describe('PlatformLinkModal (React / M5)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    Object.values(mocks).forEach((mock) => mock.mockReset())
    mocks.loadPassword.mockResolvedValue(null)
    mocks.savePassword.mockResolvedValue(undefined)
    mocks.deletePassword.mockResolvedValue(undefined)
    mocks.cancelMfa.mockResolvedValue(undefined)
    mocks.listTenants.mockResolvedValue(tenantsFixture)
    mocks.listTemplates.mockResolvedValue(pageFixture([]))
    mocks.listUploadTargets.mockResolvedValue([[], []])
    mocks.platformLogout.mockResolvedValue({
      connected: false,
      baseUrl: null,
      username: null,
      tenantId: null,
      authorities: [],
    })
  })

  it('stays fully offline when disconnected and opened without user interaction', async () => {
    const props = baseProps({ status: { ...connectedStatus(), connected: false, username: null } })
    render(<PlatformLinkModal {...props} />)

    expect(screen.getByText('OtterFlow 平台')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /登录连接/ })).toBeInTheDocument()
    await act(async () => {
      await Promise.resolve()
    })
    expect(mocks.listTenants).not.toHaveBeenCalled()
    expect(mocks.listTemplates).not.toHaveBeenCalled()
    expect(mocks.listUploadTargets).not.toHaveBeenCalled()
    expect(mocks.platformLogin).not.toHaveBeenCalled()
  })

  it('clears old tenant templates immediately when switching tenant fails', async () => {
    mocks.listTemplates
      .mockResolvedValueOnce(pageFixture([templateFixture()]))
      .mockRejectedValueOnce(new Error('租户 B 模板拉取失败'))
    mocks.switchTenant.mockResolvedValue(connectedStatus('tb'))

    render(<PlatformLinkModal {...baseProps()} />)
    await waitFor(() => expect(screen.getByText('租户A模板')).toBeInTheDocument())
    await waitFor(() => expect(screen.getByLabelText('切换目标租户')).not.toBeDisabled())

    fireEvent.change(screen.getByLabelText('切换目标租户'), { target: { value: 'tb' } })
    await waitFor(() => expect(screen.getByText(/租户 B 模板拉取失败/)).toBeInTheDocument())
    expect(screen.queryByText('租户A模板')).not.toBeInTheDocument()
  })

  it('propagates auto-switched tenant even when a newer same-session refresh supersedes it', async () => {
    let resolveSwitch!: (status: PlatformSessionStatus) => void
    const pendingSwitch = new Promise<PlatformSessionStatus>((resolve) => {
      resolveSwitch = resolve
    })
    mocks.switchTenant.mockReturnValueOnce(pendingSwitch)
    const onStatusChange = vi.fn()

    render(
      <PlatformLinkModal
        {...baseProps({
          status: connectedStatus('system'),
          onStatusChange,
        })}
      />,
    )
    await waitFor(() => expect(mocks.switchTenant).toHaveBeenCalledWith('ta'))

    // 自动切租户尚未返回时，用户输入关键字触发模板分页请求，推进全局请求序号
    fireEvent.change(screen.getByPlaceholderText('搜索模板名称或编码…'), {
      target: { value: 'TPL' },
    })
    await waitFor(() => expect(mocks.listTemplates).toHaveBeenCalledTimes(1))

    resolveSwitch(connectedStatus('ta'))
    await waitFor(() =>
      expect(onStatusChange).toHaveBeenCalledWith(
        expect.objectContaining({ connected: true, tenantId: 'ta' }),
      ),
    )
    await waitFor(() => expect(mocks.listTemplates.mock.calls.length).toBeGreaterThanOrEqual(2))
  })

  it('clears resume and error file IDs when switching tenant', async () => {
    mocks.switchTenant.mockResolvedValue(connectedStatus('tb'))
    render(<PlatformLinkModal {...baseProps({ currentFilePath: '/tmp/sample.csv' })} />)
    await waitFor(() => expect(mocks.listTemplates).toHaveBeenCalled())
    await waitFor(() => expect(screen.getByLabelText('切换目标租户')).not.toBeDisabled())

    fireEvent.click(screen.getByRole('tab', { name: '分片直投' }))
    const resumeInput = screen.getByPlaceholderText('首次上传留空') as HTMLInputElement
    fireEvent.change(resumeInput, { target: { value: '42' } })
    expect(resumeInput.value).toBe('42')

    fireEvent.click(screen.getByRole('tab', { name: '错误排障' }))
    const fileIdInput = screen.getByPlaceholderText('例如 1024') as HTMLInputElement
    fireEvent.change(fileIdInput, { target: { value: '9988' } })
    expect(fileIdInput.value).toBe('9988')

    fireEvent.change(screen.getByLabelText('切换目标租户'), { target: { value: 'tb' } })
    await waitFor(() => expect(mocks.switchTenant).toHaveBeenCalledWith('tb'))
    expect((screen.getByPlaceholderText('例如 1024') as HTMLInputElement).value).toBe('')

    fireEvent.click(screen.getByRole('tab', { name: '分片直投' }))
    expect((screen.getByPlaceholderText('首次上传留空') as HTMLInputElement).value).toBe('')
  })

  it('ignores late template response from the previous tenant after switching', async () => {
    let resolveOld!: (page: PlatformFileTemplatePage) => void
    const oldPage = new Promise<PlatformFileTemplatePage>((resolve) => {
      resolveOld = resolve
    })
    mocks.listTemplates.mockReturnValueOnce(oldPage).mockResolvedValueOnce(
      pageFixture(
        [
          templateFixture({
            id: 2,
            tenantId: 'tb',
            templateCode: 'TB_TPL',
            templateName: '租户B模板',
          }),
        ],
        { pageNo: 1 },
      ),
    )
    mocks.switchTenant.mockResolvedValue(connectedStatus('tb'))

    render(<PlatformLinkModal {...baseProps()} />)
    await waitFor(() => expect(mocks.listTemplates).toHaveBeenCalledTimes(1))

    const tenantSelect = screen.getByLabelText('切换目标租户') as HTMLSelectElement
    tenantSelect.disabled = false
    fireEvent.change(tenantSelect, { target: { value: 'tb' } })
    await waitFor(() => expect(screen.getByText('租户B模板')).toBeInTheDocument())

    await act(async () => {
      resolveOld(pageFixture([templateFixture({ templateName: '旧租户A模板' })]))
      await Promise.resolve()
    })
    expect(screen.getByText('租户B模板')).toBeInTheDocument()
    expect(screen.queryByText('旧租户A模板')).not.toBeInTheDocument()
  })

  it('logs in with MFA, saves credentials in keychain boundary and never persists password in localStorage', async () => {
    mocks.platformLogin.mockResolvedValue({
      authStatus: 'MFA_REQUIRED',
      session: null,
      challengeId: 'chal-1',
      username: 'admin',
      tenantId: null,
      mustChangePassword: false,
    })
    mocks.verifyMfa.mockResolvedValue({
      authStatus: 'LOGIN_SUCCESS',
      session: connectedStatus('ta'),
      challengeId: null,
      username: 'admin',
      tenantId: 'ta',
      mustChangePassword: false,
    })
    const props = baseProps({
      status: { ...connectedStatus(), connected: false, username: null },
    })
    render(<PlatformLinkModal {...props} />)

    fireEvent.change(screen.getByPlaceholderText('http://localhost:18080'), {
      target: { value: 'http://localhost:18080' },
    })
    fireEvent.change(screen.getByPlaceholderText('admin'), { target: { value: 'admin' } })
    fireEvent.change(screen.getByPlaceholderText('••••••••'), { target: { value: 'secret' } })
    fireEvent.click(screen.getByRole('button', { name: /登录连接/ }))

    await waitFor(() =>
      expect(mocks.platformLogin).toHaveBeenCalledWith('http://localhost:18080', 'admin', 'secret'),
    )
    expect(await screen.findByText(/已启用多因素认证/)).toBeInTheDocument()

    fireEvent.change(screen.getByPlaceholderText('6 位数字动态码，或恢复码'), {
      target: { value: '123456' },
    })
    fireEvent.click(screen.getByRole('button', { name: /完成验证/ }))

    await waitFor(() => expect(mocks.verifyMfa).toHaveBeenCalledWith('chal-1', '123456', true))
    expect(props.onStatusChange).toHaveBeenCalledWith(connectedStatus('ta'))
    expect(mocks.savePassword).toHaveBeenCalledWith('http://localhost:18080', 'admin', 'secret')
    expect(window.localStorage.getItem('ottok.platformRememberPassword')).toBe('true')
    expect(window.localStorage.getItem('ottok.platformBaseUrl')).toBe('http://localhost:18080')
    expect(window.localStorage.getItem('ottok.platformUsername')).toBe('admin')
    expect(window.localStorage.getItem('ottok.platformPassword')).toBeNull()
  })

  it('loads saved password and clears it from the keychain on explicit action', async () => {
    window.localStorage.setItem('ottok.platformUsername', 'admin')
    mocks.loadPassword.mockResolvedValue('SAVED_SECRET')
    const props = baseProps({
      status: { ...connectedStatus(), connected: false, username: null },
    })
    render(<PlatformLinkModal {...props} />)

    await waitFor(() =>
      expect((screen.getByPlaceholderText('••••••••') as HTMLInputElement).value).toBe(
        'SAVED_SECRET',
      ),
    )
    fireEvent.click(screen.getByRole('button', { name: '清除' }))
    await waitFor(() =>
      expect(
        screen.getByText(/已从系统钥匙串清除该账号的保存密码与可信设备令牌/),
      ).toBeInTheDocument(),
    )
    expect(mocks.deletePassword).toHaveBeenCalledWith('http://localhost:18080', 'admin')
    expect((screen.getByPlaceholderText('••••••••') as HTMLInputElement).value).toBe('')
  })

  it('supports template pagination and exports local schema contract', async () => {
    const tpl1 = templateFixture()
    const tpl2 = templateFixture({
      id: 2,
      templateCode: 'TA_TPL_2',
      templateName: '租户A模板 2',
    })
    mocks.listTemplates
      .mockResolvedValueOnce(pageFixture([tpl1], { total: 30, pageNo: 1, hasMore: true }))
      .mockResolvedValueOnce(pageFixture([tpl2], { total: 30, pageNo: 2, hasMore: false }))
    mocks.platformTemplateToSchema.mockResolvedValue({
      schemaVersion: 'ottok-schema-v1',
      name: 'TA_TPL_2',
      delimiter: ',',
      csvQuoted: true,
      hasHeader: true,
      amountColumn: 3,
      trailer: null,
      columnRules: [],
    })
    mocks.pickSavePath.mockResolvedValue('/mock/out/ta_tpl_2.ottok-schema.json')
    mocks.writeTextFile.mockResolvedValue(undefined)

    render(<PlatformLinkModal {...baseProps()} />)
    await waitFor(() => expect(screen.getByText('租户A模板')).toBeInTheDocument())
    expect(screen.getByText(/第 1 \/ 2 页/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /下一页/ }))
    await waitFor(() => expect(screen.getByText('租户A模板 2')).toBeInTheDocument())
    expect(mocks.listTemplates).toHaveBeenLastCalledWith('', 2, 15)
    expect(screen.getByText(/第 2 \/ 2 页/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '导出本地契约' }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    expect(mocks.pickSavePath).toHaveBeenCalledWith('ta_tpl_2.ottok-schema.json')
    expect(String(mocks.writeTextFile.mock.calls[0][1])).toContain('"name": "TA_TPL_2"')
    expect(screen.getByText(/已保存平台契约模板/)).toBeInTheDocument()
  })

  it('runs chunk upload with resume fileId, confirmArrival and task progress bridge', async () => {
    mocks.listUploadTargets.mockResolvedValue([
      [
        {
          tenantId: 'ta',
          calendarCode: 'DAILY',
          workflowDefinitionId: 1,
          workflowCode: 'WF',
          workflowName: '日终',
          fileGroupCode: 'GRP',
        },
      ],
      [{ id: 1, channelCode: 'CH1', channelName: '主通道' }],
    ])
    mocks.platformUploadChunked.mockImplementation(
      async (_taskId: string, _request: unknown, onProgress?: (p: unknown) => void) => {
        onProgress?.({
          bytesProcessed: 1024,
          totalBytes: 1024,
          linesProcessed: 10,
          throughputMbS: 1,
          done: true,
        })
        return {
          fileId: 42,
          fileName: 'orders.csv',
          totalBytes: 1024,
          totalChunks: 1,
          skippedChunks: 1,
          confirmedArrival: false,
          elapsedMs: 20,
        }
      },
    )
    const props = baseProps({ currentFilePath: '/tmp/orders.csv' })
    render(<PlatformLinkModal {...props} />)
    await waitFor(() => expect(mocks.listUploadTargets).toHaveBeenCalled())

    fireEvent.click(screen.getByRole('tab', { name: '分片直投' }))
    expect((screen.getByLabelText('接收通道（channelCode）') as HTMLSelectElement).value).toBe(
      'CH1',
    )
    fireEvent.change(screen.getByPlaceholderText('首次上传留空'), {
      target: { value: '42' },
    })
    fireEvent.click(screen.getByLabelText(/全部分片合并完成后自动调用/))
    fireEvent.click(screen.getByRole('button', { name: /开始 4 MiB 流式分片直投/ }))

    await waitFor(() => expect(mocks.platformUploadChunked).toHaveBeenCalledTimes(1))
    expect(mocks.platformUploadChunked.mock.calls[0][0]).toBe('platform-upload-test')
    expect(mocks.platformUploadChunked.mock.calls[0][1]).toEqual({
      filePath: '/tmp/orders.csv',
      channelCode: 'CH1',
      confirmArrival: false,
      resumeFileId: 42,
    })
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'platform-upload-test',
      '平台分片直投（CH1）',
      '/tmp/orders.csv',
    )
    expect(props.onClose).toHaveBeenCalledTimes(1)
    expect(props.onTaskProgress).toHaveBeenCalledWith(
      'platform-upload-test',
      expect.objectContaining({ bytesProcessed: 1024, done: true }),
    )
    expect(props.onNotify).toHaveBeenCalledWith('info', expect.stringContaining('续传跳过 1 片'))
    expect(props.onTaskEnd).toHaveBeenCalledWith(
      'platform-upload-test',
      expect.objectContaining({
        status: 'success',
        summary: expect.stringContaining('续传跳过 1 片'),
      }),
    )
  })

  it('validates fileId and downloads error rows then opens the file locally', async () => {
    mocks.pickSavePath.mockResolvedValue('/mock/out/file-99-errors.csv')
    mocks.platformDownloadErrors.mockResolvedValue({
      fileId: 99,
      savedPath: '/mock/out/file-99-errors.csv',
      bytesWritten: 2048,
    })
    const props = baseProps()
    render(<PlatformLinkModal {...props} />)
    await waitFor(() => expect(mocks.listTemplates).toHaveBeenCalled())

    fireEvent.click(screen.getByRole('tab', { name: '错误排障' }))
    const input = screen.getByPlaceholderText('例如 1024')
    fireEvent.change(input, { target: { value: 'abc' } })
    fireEvent.click(screen.getByRole('button', { name: /拉取并打开排障/ }))
    expect(await screen.findByText('请输入有效的平台文件 ID（正整数）')).toBeInTheDocument()
    expect(mocks.pickSavePath).not.toHaveBeenCalled()

    fireEvent.change(input, { target: { value: '99' } })
    fireEvent.click(screen.getByRole('button', { name: /拉取并打开排障/ }))
    await waitFor(() =>
      expect(mocks.platformDownloadErrors).toHaveBeenCalledWith(99, '/mock/out/file-99-errors.csv'),
    )
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      expect.stringContaining('/mock/out/file-99-errors.csv'),
    )
    expect(props.onOpenLocalFile).toHaveBeenCalledWith('/mock/out/file-99-errors.csv')
    expect(props.onClose).toHaveBeenCalledTimes(1)
  })

  it('logs out and clears tenant-scoped state before returning to offline mode', async () => {
    mocks.listTemplates.mockResolvedValue(pageFixture([templateFixture()]))
    const onStatusChange = vi.fn()
    const props = baseProps({ onStatusChange })
    function Harness() {
      const [status, setStatus] = useState<PlatformSessionStatus>(props.status)
      return (
        <PlatformLinkModal
          {...props}
          status={status}
          onStatusChange={(next) => {
            onStatusChange(next)
            setStatus(next)
          }}
        />
      )
    }
    render(<Harness />)
    await waitFor(() => expect(screen.getByText('租户A模板')).toBeInTheDocument())

    fireEvent.click(screen.getByRole('button', { name: /断开/ }))
    await waitFor(() => expect(mocks.platformLogout).toHaveBeenCalledTimes(1))
    expect(onStatusChange).toHaveBeenCalledWith({
      connected: false,
      baseUrl: null,
      username: null,
      tenantId: null,
      authorities: [],
    })
    expect(props.onNotify).toHaveBeenCalledWith('info', '已断开平台连接，恢复纯离线模式')
    expect(screen.getByRole('button', { name: /登录连接/ })).toBeInTheDocument()
    expect(screen.queryByText('租户A模板')).not.toBeInTheDocument()
  })

  it('hydrates saved password only once when opened via deepLink with a new server', async () => {
    window.localStorage.setItem('ottok.platformBaseUrl', 'http://old-server:18080')
    window.localStorage.setItem('ottok.platformUsername', 'admin')
    mocks.loadPassword.mockResolvedValue('NEW_SERVER_SECRET')

    const { rerender } = render(
      <PlatformLinkModal
        {...baseProps({
          open: false,
          status: {
            connected: false,
            baseUrl: null,
            username: null,
            tenantId: null,
            authorities: [],
          },
        })}
      />,
    )

    rerender(
      <PlatformLinkModal
        {...baseProps({
          open: true,
          status: {
            connected: false,
            baseUrl: null,
            username: null,
            tenantId: null,
            authorities: [],
          },
          deepLink: {
            action: 'errors',
            server: 'http://new-server:18080',
            fileId: 88,
            channelCode: null,
            templateCode: null,
          },
        })}
      />,
    )

    await waitFor(() =>
      expect(mocks.loadPassword).toHaveBeenCalledWith('http://new-server:18080', 'admin'),
    )
    expect(mocks.loadPassword).toHaveBeenCalledTimes(1)
  })

  it('prevents concurrent chunked uploads from colliding or cross-talking taskIds', async () => {
    mocks.listUploadTargets.mockResolvedValue([
      [],
      [{ id: 1, channelCode: 'CH1', channelName: '主通道' }],
    ])
    let resolveUploadA!: (value: unknown) => void
    let progressA: ((progress: unknown) => void) | undefined
    mocks.platformUploadChunked.mockImplementationOnce(
      (_taskId: string, _req: unknown, onProgress?: (p: unknown) => void) => {
        progressA = onProgress
        return new Promise((resolve) => {
          resolveUploadA = resolve
        })
      },
    )

    const onTaskStart = vi.fn()
    const onTaskProgress = vi.fn()
    const onTaskEnd = vi.fn()
    const props = baseProps({
      open: true,
      currentFilePath: '/tmp/orders.csv',
      onTaskStart,
      onTaskProgress,
      onTaskEnd,
    })

    const { rerender } = render(<PlatformLinkModal {...props} />)
    await waitFor(() => expect(mocks.listUploadTargets).toHaveBeenCalled())
    fireEvent.click(screen.getByRole('tab', { name: '分片直投' }))

    // 启动上传 A
    fireEvent.click(screen.getByRole('button', { name: /开始 4 MiB 流式分片直投/ }))
    await waitFor(() => expect(onTaskStart).toHaveBeenCalledTimes(1))
    const taskIdA = onTaskStart.mock.calls[0][0] as string

    // 上传 A 仍在运行时再次打开弹窗并尝试启动上传 B：必须被拒绝，且不会启动第二次 IPC
    rerender(<PlatformLinkModal {...props} open={false} />)
    rerender(<PlatformLinkModal {...props} open={true} />)
    fireEvent.click(screen.getByRole('button', { name: /开始 4 MiB 流式分片直投/ }))
    expect(
      await screen.findByText('当前已有平台分片直投任务正在运行，请等待完成后再发起'),
    ).toBeInTheDocument()
    expect(mocks.platformUploadChunked).toHaveBeenCalledTimes(1)
    expect(onTaskStart).toHaveBeenCalledTimes(1)

    // 上传 A 的进度与结束都精确绑定在 taskIdA 上
    progressA?.({
      bytesProcessed: 1024,
      totalBytes: 2048,
      linesProcessed: 10,
      throughputMbS: 2.5,
      done: false,
    })
    expect(onTaskProgress).toHaveBeenCalledWith(
      taskIdA,
      expect.objectContaining({ bytesProcessed: 1024 }),
    )

    await act(async () => {
      resolveUploadA({
        fileId: 77,
        fileName: 'orders.csv',
        totalBytes: 2048,
        totalChunks: 1,
        skippedChunks: 0,
        confirmedArrival: true,
        elapsedMs: 120,
      })
      await Promise.resolve()
    })
    await waitFor(() =>
      expect(onTaskEnd).toHaveBeenCalledWith(
        taskIdA,
        expect.objectContaining({
          status: 'success',
          summary: expect.stringContaining('fileId=77'),
        }),
      ),
    )
  })

  it('renders plain username badge without "@ null" when non-admin session has null tenantId', () => {
    render(
      <PlatformLinkModal
        {...baseProps({
          status: {
            connected: true,
            baseUrl: 'http://localhost:18080',
            username: 'operator',
            tenantId: null,
            authorities: ['ROLE_TENANT_USER'],
          },
        })}
      />,
    )

    expect(screen.getByText('operator')).toBeInTheDocument()
    expect(screen.queryByText(/operator\s*@\s*null/)).not.toBeInTheDocument()
  })

  it('不会把其他服务器的深链模板编码发送给当前连接', async () => {
    render(
      <PlatformLinkModal
        {...baseProps({
          open: true,
          deepLink: {
            action: 'template',
            server: 'http://other-server:18080',
            channelCode: null,
            fileId: null,
            templateCode: 'TPL_OTHER',
          },
        })}
      />,
    )
    await waitFor(() => expect(mocks.listTemplates).toHaveBeenCalled())
    expect(mocks.listTemplates).not.toHaveBeenCalledWith('TPL_OTHER', 1, 15)
  })

  it('localizes and highlights target template on deepLink templateCode and shows feedback when missing (Q5)', async () => {
    const allTemplates = [
      {
        id: 101,
        templateCode: 'TPL_ALPHA',
        templateName: '对账模板 A',
        charset: 'UTF-8',
        delimiter: ',',
        description: 'A',
      },
      {
        id: 102,
        templateCode: 'TPL_BETA',
        templateName: '清算模板 B',
        charset: 'UTF-8',
        delimiter: '|',
        description: 'B',
      },
    ]
    mocks.listTemplates.mockImplementation(async (keyword: string) => {
      const q = keyword.trim().toLowerCase()
      const items = q
        ? allTemplates.filter((item) => item.templateCode.toLowerCase().includes(q))
        : allTemplates
      return { items, total: items.length, pageNo: 1, pageSize: 15, hasMore: false }
    })

    // 1. 冷启动深链直达 TPL_ALPHA
    const { rerender } = render(
      <PlatformLinkModal
        {...baseProps({
          open: true,
          deepLink: {
            action: 'template',
            server: 'http://localhost:18080',
            channelCode: null,
            fileId: null,
            templateCode: 'TPL_ALPHA',
          },
        })}
      />,
    )

    await waitFor(() => expect(mocks.listTemplates).toHaveBeenCalledWith('TPL_ALPHA', 1, 15))
    expect(await screen.findByText('对账模板 A')).toBeInTheDocument()
    expect(screen.getByText('已定位')).toBeInTheDocument()
    expect(screen.queryByText('清算模板 B')).not.toBeInTheDocument()

    // 2. 再次收到 TPL_BETA 深链：立即切换定位到 TPL_BETA
    rerender(
      <PlatformLinkModal
        {...baseProps({
          open: true,
          deepLink: {
            action: 'template',
            server: 'http://localhost:18080',
            channelCode: null,
            fileId: null,
            templateCode: 'TPL_BETA',
          },
        })}
      />,
    )

    await waitFor(() => expect(mocks.listTemplates).toHaveBeenCalledWith('TPL_BETA', 1, 15))
    expect(await screen.findByText('清算模板 B')).toBeInTheDocument()
    expect(screen.queryByText('对账模板 A')).not.toBeInTheDocument()

    // 3. 模板不存在时给出明确未找到提示
    rerender(
      <PlatformLinkModal
        {...baseProps({
          open: true,
          deepLink: {
            action: 'template',
            server: 'http://localhost:18080',
            channelCode: null,
            fileId: null,
            templateCode: 'TPL_MISSING',
          },
        })}
      />,
    )

    await waitFor(() => expect(mocks.listTemplates).toHaveBeenCalledWith('TPL_MISSING', 1, 15))
    expect(await screen.findByText('未找到匹配「TPL_MISSING」的文件模板')).toBeInTheDocument()
  })
})
