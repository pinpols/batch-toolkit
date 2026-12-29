import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/app/App'
import { resetRightDrawerStateForTest } from '@/hooks/useRightDrawer'
import { useTaskQueueStore } from '@/stores/taskQueue'
import type {
  FileInspectReport,
  FileSniffResult,
  PlatformFileTemplatePage,
  PlatformFileTemplateSummary,
  PlatformSessionStatus,
  PlatformTenantSummary,
  TaskHistoryRecord,
} from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  getPlatformStatus: vi.fn(),
  sniffFile: vi.fn(),
  inspectFile: vi.fn(),
  platformLogin: vi.fn(),
  platformLogout: vi.fn(),
  platformListUploadTargets: vi.fn(),
  platformUploadChunked: vi.fn(),
  platformDownloadErrors: vi.fn(),
  platformTemplateToSchema: vi.fn(),
  pickSavePath: vi.fn(),
  writeTextFile: vi.fn(),
  platformListTenants: vi.fn(),
  platformSwitchTenant: vi.fn(),
  platformListTemplates: vi.fn(),
  platformLoadSavedPassword: vi.fn(),
  platformSavePassword: vi.fn(),
  platformDeleteSavedPassword: vi.fn(),
  platformCancelMfa: vi.fn(),
  platformVerifyMfa: vi.fn(),
}))

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/ipc')>()
  return {
    ...actual,
    createTaskId: (prefix: string) => `${prefix}-test`,
    getPlatformStatus: (...args: unknown[]) => mocks.getPlatformStatus(...args),
    sniffFile: (...args: unknown[]) => mocks.sniffFile(...args),
    inspectFile: (...args: unknown[]) => mocks.inspectFile(...args),
    platformLogin: (...args: unknown[]) => mocks.platformLogin(...args),
    platformLogout: (...args: unknown[]) => mocks.platformLogout(...args),
    platformListUploadTargets: (...args: unknown[]) => mocks.platformListUploadTargets(...args),
    platformUploadChunked: (...args: unknown[]) => mocks.platformUploadChunked(...args),
    platformDownloadErrors: (...args: unknown[]) => mocks.platformDownloadErrors(...args),
    platformTemplateToSchema: (...args: unknown[]) => mocks.platformTemplateToSchema(...args),
    pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
    writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
  }
})

vi.mock('@/lib/ipcOps', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/ipcOps')>()
  return {
    ...actual,
    platformListTenants: (...args: unknown[]) => mocks.platformListTenants(...args),
    platformSwitchTenant: (...args: unknown[]) => mocks.platformSwitchTenant(...args),
    platformListTemplates: (...args: unknown[]) => mocks.platformListTemplates(...args),
    platformLoadSavedPassword: (...args: unknown[]) => mocks.platformLoadSavedPassword(...args),
    platformSavePassword: (...args: unknown[]) => mocks.platformSavePassword(...args),
    platformDeleteSavedPassword: (...args: unknown[]) => mocks.platformDeleteSavedPassword(...args),
    platformCancelMfa: (...args: unknown[]) => mocks.platformCancelMfa(...args),
    platformVerifyMfa: (...args: unknown[]) => mocks.platformVerifyMfa(...args),
  }
})

const tenantsFixture: PlatformTenantSummary[] = [
  { tenantId: 'ta', tenantName: 'Tenant A', status: 'ACTIVE' },
  { tenantId: 'tb', tenantName: 'Tenant B', status: 'ACTIVE' },
]

function connectedStatus(tenantId = 'ta'): PlatformSessionStatus {
  return {
    connected: true,
    baseUrl: 'http://localhost:18080',
    username: 'admin',
    tenantId,
    authorities: ['ROLE_ADMIN'],
  }
}

function disconnectedStatus(): PlatformSessionStatus {
  return { connected: false, baseUrl: null, username: null, tenantId: null, authorities: [] }
}

function sniffFixture(path: string): FileSniffResult {
  const fileName = path.split(/[\\/]/).filter(Boolean).pop() || path
  return {
    fileName,
    byteSize: 1024,
    isChkFile: false,
    pairedChkPath: `${path}.chk`,
    pairedDataPath: null,
    hasUtf8Bom: false,
    lineEnding: 'LF',
    suggestedDelimiter: ',',
    suggestedFixedByteWidth: null,
    estimatedColumns: 3,
    sampleLines: 2,
  }
}

function inspectFixture(): FileInspectReport {
  return {
    fileName: 'orders-2026-12.csv',
    byteSize: 1024,
    lineCount: 10,
    blankLines: 0,
    sha256: 'a'.repeat(64),
    hasUtf8Bom: false,
    lineEnding: 'LF',
    invalidUtf8Lines: 0,
    formatMismatchLines: 0,
    expectedColumns: 3,
    elapsedMs: 1,
    throughputMbS: 1,
    issues: [],
    healthy: true,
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
  return { items, total: items.length, pageNo: 1, pageSize: 15, hasMore: false, ...overrides }
}

describe('App M5 platform integration (React)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.style.colorScheme = ''
    resetRightDrawerStateForTest()
    useTaskQueueStore.getState().reset()
    Object.values(mocks).forEach((mock) => mock.mockReset())
    mocks.getPlatformStatus.mockResolvedValue(disconnectedStatus())
    mocks.sniffFile.mockImplementation(async (path: string) => sniffFixture(path))
    mocks.inspectFile.mockResolvedValue(inspectFixture())
    mocks.platformLoadSavedPassword.mockResolvedValue(null)
    mocks.platformSavePassword.mockResolvedValue(undefined)
    mocks.platformDeleteSavedPassword.mockResolvedValue(undefined)
    mocks.platformCancelMfa.mockResolvedValue(undefined)
    mocks.platformListTenants.mockResolvedValue(tenantsFixture)
    mocks.platformListTemplates.mockResolvedValue(pageFixture([]))
    mocks.platformListUploadTargets.mockResolvedValue([[], []])
    mocks.platformLogout.mockResolvedValue(disconnectedStatus())
  })

  it('keeps offline zero requests, then drives login/MFA, tenant switch and template pagination', async () => {
    mocks.platformLogin.mockResolvedValue({
      authStatus: 'MFA_REQUIRED',
      session: null,
      challengeId: 'chal-1',
      username: 'admin',
      tenantId: null,
      mustChangePassword: false,
    })
    mocks.platformVerifyMfa.mockResolvedValue({
      authStatus: 'LOGIN_SUCCESS',
      session: connectedStatus('system'),
      challengeId: null,
      username: 'admin',
      tenantId: 'system',
      mustChangePassword: false,
    })
    mocks.platformSwitchTenant.mockImplementation(async (tenantId: string) =>
      connectedStatus(tenantId),
    )
    const tplA = templateFixture()
    const tplB = templateFixture({
      id: 2,
      tenantId: 'tb',
      templateCode: 'TB_TPL',
      templateName: '租户B模板',
    })
    const tplB2 = templateFixture({
      id: 3,
      tenantId: 'tb',
      templateCode: 'TB_TPL_2',
      templateName: '租户B模板 2',
    })
    mocks.platformListTemplates
      .mockResolvedValueOnce(pageFixture([tplA], { total: 30, pageNo: 1, hasMore: true }))
      .mockResolvedValueOnce(pageFixture([tplB], { total: 30, pageNo: 1, hasMore: true }))
      .mockResolvedValueOnce(pageFixture([tplB2], { total: 30, pageNo: 2, hasMore: false }))

    render(<App />)
    await waitFor(() => expect(mocks.getPlatformStatus).toHaveBeenCalledTimes(1))

    // 离线启动与打开平台弹窗不得触发任何平台远端请求
    fireEvent.click(screen.getByRole('button', { name: 'OtterFlow 平台' }))
    expect(screen.getByRole('button', { name: /登录连接/ })).toBeInTheDocument()
    expect(mocks.platformLogin).not.toHaveBeenCalled()
    expect(mocks.platformListTenants).not.toHaveBeenCalled()
    expect(mocks.platformListTemplates).not.toHaveBeenCalled()
    expect(mocks.platformListUploadTargets).not.toHaveBeenCalled()
    expect(mocks.platformUploadChunked).not.toHaveBeenCalled()
    expect(mocks.platformDownloadErrors).not.toHaveBeenCalled()

    fireEvent.change(screen.getByPlaceholderText('admin'), { target: { value: 'admin' } })
    fireEvent.change(screen.getByPlaceholderText('••••••••'), { target: { value: 'secret' } })
    fireEvent.click(screen.getByRole('button', { name: /登录连接/ }))

    await waitFor(() =>
      expect(mocks.platformLogin).toHaveBeenCalledWith('http://localhost:18080', 'admin', 'secret'),
    )
    const mfaInput = await screen.findByPlaceholderText('6 位数字动态码，或恢复码')
    fireEvent.change(mfaInput, { target: { value: '123456' } })
    fireEvent.click(screen.getByRole('button', { name: /完成验证/ }))

    await waitFor(() =>
      expect(mocks.platformVerifyMfa).toHaveBeenCalledWith('chal-1', '123456', true),
    )
    fireEvent.click(await screen.findByRole('tab', { name: '模板契约' }))
    await waitFor(() => expect(screen.getByText('租户A模板')).toBeInTheDocument())
    await waitFor(() => expect(screen.getByLabelText('切换目标租户')).not.toBeDisabled())
    expect(mocks.platformSwitchTenant).toHaveBeenCalledWith('ta')
    expect(mocks.platformListTemplates).toHaveBeenCalledWith('', 1, 15)
    expect((screen.getByLabelText('切换目标租户') as HTMLSelectElement).value).toBe('ta')
    expect(screen.getByText('admin@ta')).toBeInTheDocument()

    // 密码只在钥匙串边界保存，不进入 localStorage
    expect(mocks.platformSavePassword).toHaveBeenCalledWith(
      'http://localhost:18080',
      'admin',
      'secret',
    )
    const storageValues = Array.from(
      { length: window.localStorage.length },
      (_, index) => window.localStorage.getItem(window.localStorage.key(index) ?? '') ?? '',
    )
    expect(storageValues.some((value) => value.includes('secret'))).toBe(false)

    // 切换租户清空旧租户模板，再从新租户第一页开始分页
    fireEvent.change(screen.getByLabelText('切换目标租户'), { target: { value: 'tb' } })
    await waitFor(() => expect(screen.getByText('租户B模板')).toBeInTheDocument())
    expect(screen.queryByText('租户A模板')).not.toBeInTheDocument()
    expect(mocks.platformSwitchTenant).toHaveBeenLastCalledWith('tb')

    fireEvent.click(screen.getByRole('button', { name: /下一页/ }))
    await waitFor(() => expect(screen.getByText('租户B模板 2')).toBeInTheDocument())
    expect(mocks.platformListTemplates).toHaveBeenLastCalledWith('', 2, 15)
    expect(screen.getByText(/第 2 \/ 2 页/)).toBeInTheDocument()
  })

  it('bridges chunked resume upload into sidecar task history and downloads error rows then opens them in Explore', async () => {
    mocks.getPlatformStatus.mockResolvedValue(connectedStatus('ta'))
    mocks.platformListTemplates.mockResolvedValue(pageFixture([templateFixture()], { total: 1 }))
    mocks.platformListUploadTargets.mockResolvedValue([
      [
        {
          tenantId: 'ta',
          calendarCode: 'DAILY',
          workflowDefinitionId: 1,
          workflowCode: 'WF',
          workflowName: '日终',
          fileGroupCode: 'GRP_INBOUND',
        },
      ],
      [{ id: 1, channelCode: 'CH1', channelName: '主通道' }],
    ])
    mocks.platformUploadChunked.mockImplementation(
      async (_taskId: string, _request: unknown, onProgress?: (p: unknown) => void) => {
        onProgress?.({
          bytesProcessed: 2_097_152,
          totalBytes: 4_194_304,
          linesProcessed: 60000,
          throughputMbS: 4.2,
          done: true,
        })
        return {
          fileId: 42,
          fileName: 'orders-2026-12.csv',
          totalBytes: 4_194_304,
          totalChunks: 4,
          skippedChunks: 1,
          confirmedArrival: true,
          elapsedMs: 320,
        }
      },
    )
    mocks.pickSavePath.mockResolvedValue('/mock/out/file-99-errors.csv')
    mocks.platformDownloadErrors.mockResolvedValue({
      fileId: 99,
      savedPath: '/mock/out/file-99-errors.csv',
      bytesWritten: 1024,
    })

    render(<App />)
    await waitFor(() => expect(screen.getByText('admin@ta')).toBeInTheDocument())

    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))
    await waitFor(() =>
      expect(JSON.parse(window.localStorage.getItem('ottok.recentFiles') ?? '[]')).toContain(
        '/mock/orders-2026-12.csv',
      ),
    )

    fireEvent.click(screen.getByRole('button', { name: 'OtterFlow 平台' }))
    await waitFor(() => expect(screen.getByRole('tab', { name: '模板契约' })).toBeInTheDocument())
    fireEvent.click(screen.getByRole('tab', { name: '模板契约' }))
    await waitFor(() => expect(screen.getByText('租户A模板')).toBeInTheDocument())
    fireEvent.click(screen.getByRole('tab', { name: '分片直投' }))
    await waitFor(() => expect(mocks.platformListUploadTargets).toHaveBeenCalled())
    fireEvent.change(screen.getByPlaceholderText('首次上传留空'), { target: { value: '42' } })
    fireEvent.click(screen.getByRole('button', { name: /开始 4 MiB 流式分片直投/ }))

    await waitFor(() => expect(mocks.platformUploadChunked).toHaveBeenCalledTimes(1))
    expect(mocks.platformUploadChunked.mock.calls[0][0]).toBe('platform-upload-test')
    expect(mocks.platformUploadChunked.mock.calls[0][1]).toEqual({
      filePath: '/mock/orders-2026-12.csv',
      channelCode: 'CH1',
      confirmArrival: true,
      resumeFileId: 42,
    })
    expect(await screen.findByText(/平台分片直投（CH1）已完成/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '关闭平台联动窗口' })).not.toBeInTheDocument()

    await waitFor(() => {
      const raw = window.localStorage.getItem('ottok.mock.taskHistory')
      const records = raw ? (JSON.parse(raw) as TaskHistoryRecord[]) : []
      const uploadRecord = records.find((record) => record.label === '平台分片直投（CH1）')
      expect(uploadRecord).toMatchObject({
        module: 'platform',
        label: '平台分片直投（CH1）',
        status: 'success',
        inputPath: '/mock/orders-2026-12.csv',
      })
      expect(uploadRecord?.summary).toContain('直投完成')
    })

    // 重新打开平台弹窗，错误排障下载后自动关闭并在浏览检索页打开文件
    fireEvent.click(screen.getByRole('button', { name: 'OtterFlow 平台' }))
    await waitFor(() => expect(screen.getByRole('tab', { name: '错误排障' })).toBeInTheDocument())
    fireEvent.click(screen.getByRole('tab', { name: '错误排障' }))
    fireEvent.change(screen.getByPlaceholderText('例如 1024'), { target: { value: '99' } })
    fireEvent.click(screen.getByRole('button', { name: /拉取并打开排障/ }))

    await waitFor(() =>
      expect(mocks.platformDownloadErrors).toHaveBeenCalledWith(99, '/mock/out/file-99-errors.csv'),
    )
    await waitFor(() =>
      expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('浏览检索'),
    )
    expect(screen.queryByRole('button', { name: '关闭平台联动窗口' })).not.toBeInTheDocument()
    await waitFor(() =>
      expect(JSON.parse(window.localStorage.getItem('ottok.recentFiles') ?? '[]')).toContain(
        '/mock/out/file-99-errors.csv',
      ),
    )
  })

  it('logs out from the platform modal and restores offline sidebar state', async () => {
    mocks.getPlatformStatus.mockResolvedValue(connectedStatus('ta'))
    mocks.platformListTemplates.mockResolvedValue(pageFixture([templateFixture()]))
    render(<App />)
    await waitFor(() => expect(screen.getByText('admin@ta')).toBeInTheDocument())

    fireEvent.click(screen.getByRole('button', { name: 'OtterFlow 平台' }))
    await waitFor(() => expect(screen.getByRole('tab', { name: '模板契约' })).toBeInTheDocument())
    fireEvent.click(screen.getByRole('tab', { name: '模板契约' }))
    await waitFor(() => expect(screen.getByText('租户A模板')).toBeInTheDocument())
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /断开/ }))
      await Promise.resolve()
    })
    await waitFor(() => expect(mocks.platformLogout).toHaveBeenCalledTimes(1))
    expect(await screen.findByRole('button', { name: /登录连接/ })).toBeInTheDocument()
    await waitFor(() => expect(screen.queryByText('admin@ta')).not.toBeInTheDocument())
    expect(await screen.findByText('已断开平台连接，恢复纯离线模式')).toBeInTheDocument()
  })

  it('renders plain username without @null when connected session has null tenantId', async () => {
    mocks.getPlatformStatus.mockResolvedValue({
      connected: true,
      baseUrl: 'http://localhost:18080',
      username: 'admin',
      tenantId: null,
      authorities: ['ROLE_ADMIN'],
    })
    render(<App />)

    await waitFor(() => expect(screen.getByText('admin')).toBeInTheDocument())
    expect(screen.queryByText('admin@null')).not.toBeInTheDocument()
  })
})
