import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { FileSniffResult } from '@/types/toolkit'

const mockSniffFile = vi.fn()
const mockInspectFile = vi.fn()
const mockPreviewLines = vi.fn()
const mockAppendTaskHistory = vi.fn()
const mockSyncActiveTasks = vi.fn()
const mockPickLocalFile = vi.fn()
const mockListenFileDrop = vi.fn()
let fileDropHandler: ((paths: string[]) => void) | null = null

vi.mock('@/lib/ipc', () => ({
  appendTaskHistory: (...args: unknown[]) => mockAppendTaskHistory(...args),
  cancelTask: vi.fn().mockResolvedValue(true),
  createTaskId: (prefix: string) => `${prefix}-test`,
  getPlatformStatus: vi.fn().mockResolvedValue({
    connected: false,
    baseUrl: null,
    username: null,
    tenantId: null,
    authorities: [],
  }),
  inspectFile: (...args: unknown[]) => mockInspectFile(...args),
  inspectGzip: vi.fn(),
  inspectJsonl: vi.fn(),
  listTaskHistory: vi.fn().mockResolvedValue([]),
  listenFileDrop: (...args: unknown[]) => mockListenFileDrop(...args),
  pickLocalFile: (...args: unknown[]) => mockPickLocalFile(...args),
  pickSavePath: vi.fn(),
  previewLines: (...args: unknown[]) => mockPreviewLines(...args),
  previewTail: vi.fn(),
  revealInFolder: vi.fn(),
  searchFile: vi.fn(),
  sniffFile: (...args: unknown[]) => mockSniffFile(...args),
  syncActiveTasks: (...args: unknown[]) => mockSyncActiveTasks(...args),
  syncWindowTheme: vi.fn().mockResolvedValue(undefined),
  takeInitialDeepLink: vi.fn().mockResolvedValue(null),
  takeInitialLaunchFile: vi.fn().mockResolvedValue(null),
  takeInterruptedTasks: vi.fn().mockResolvedValue([]),
  validateRules: vi.fn(),
  writeTextFile: vi.fn(),
}))

vi.mock('@/lib/ipcOps', () => ({
  checkAppUpdate: vi.fn(),
  getDiagnosticSummary: vi.fn(),
  listenDeepLink: vi.fn().mockResolvedValue(() => {}),
  listenMenuAction: vi.fn().mockResolvedValue(() => {}),
  logFrontendEvent: vi.fn().mockResolvedValue(undefined),
  openLocalDataDir: vi.fn(),
  platformCancelMfa: vi.fn(),
  platformDeleteSavedPassword: vi.fn(),
  platformListTemplates: vi.fn(),
  platformListTenants: vi.fn(),
  platformLoadSavedPassword: vi.fn().mockResolvedValue(null),
  platformSavePassword: vi.fn(),
  platformSwitchTenant: vi.fn(),
  platformVerifyMfa: vi.fn(),
}))

import App from '@/App.vue'

function makeSniff(fileName: string, byteSize = 30 * 1024 * 1024): FileSniffResult {
  return {
    fileName,
    byteSize,
    isChkFile: false,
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

describe('App root race & task outcome regression', () => {
  beforeEach(() => {
    window.localStorage.clear()
    vi.clearAllMocks()
    fileDropHandler = null
    mockAppendTaskHistory.mockResolvedValue(undefined)
    mockSyncActiveTasks.mockResolvedValue(undefined)
    mockListenFileDrop.mockImplementation(async (onDrop: (paths: string[]) => void) => {
      fileDropHandler = onDrop
      return () => {
        fileDropHandler = null
      }
    })
  })

  it('ignores stale sniffFile response and stale error when rapidly switching or clearing files', async () => {
    let resolveSlowA!: (v: FileSniffResult) => void
    let rejectSlowC!: (err: Error) => void

    mockSniffFile
      .mockReturnValueOnce(
        new Promise<FileSniffResult>((resolve) => {
          resolveSlowA = resolve
        }),
      )
      .mockResolvedValueOnce(makeSniff('file-b.csv'))
      .mockReturnValueOnce(
        new Promise<FileSniffResult>((_resolve, reject) => {
          rejectSlowC = reject
        }),
      )

    const wrapper = mount(App)
    await flushPromises()
    expect(fileDropHandler).not.toBeNull()

    // 1. 拖入慢文件 A，紧接着拖入快文件 B
    fileDropHandler!(['/tmp/file-a.csv'])
    fileDropHandler!(['/tmp/file-b.csv'])
    await flushPromises()

    expect(wrapper.text()).toContain('file-b.csv')

    // A 的慢识别此时返回，绝不能覆盖当前文件 B
    resolveSlowA(makeSniff('file-a.csv'))
    await flushPromises()
    expect(wrapper.text()).toContain('file-b.csv')
    expect(wrapper.text()).not.toContain('file-a.csv')

    // 2. 拖入慢文件 C，在途时清空文件，随后 C 报错：必须保持清空状态且不弹过期错误
    fileDropHandler!(['/tmp/file-c.csv'])
    const clearBtn = wrapper.find('button[title="关闭当前文件"]')
    expect(clearBtn.exists()).toBe(true)
    await clearBtn.trigger('click')
    await flushPromises()

    rejectSlowC(new Error('读取旧文件 C 失败'))
    await flushPromises()

    expect(wrapper.text()).not.toContain('file-b.csv')
    expect(wrapper.text()).not.toContain('file-c.csv')
    expect(wrapper.text()).not.toContain('读取旧文件 C 失败')

    wrapper.unmount()
  })

  it('records real error status and original inputPath in task history when file switches during failing inspect', async () => {
    let rejectInspectA!: (err: Error) => void
    mockSniffFile
      .mockResolvedValueOnce(makeSniff('a.csv', 1024))
      .mockResolvedValueOnce(makeSniff('b.csv', 30 * 1024 * 1024))

    mockInspectFile.mockReturnValueOnce(
      new Promise((_resolve, reject) => {
        rejectInspectA = reject
      }),
    )

    const wrapper = mount(App)
    await flushPromises()

    // 打开小文件 A 自动触发预检
    fileDropHandler!(['/tmp/a.csv'])
    await flushPromises()
    expect(mockInspectFile).toHaveBeenCalledTimes(1)

    // 预检 A 在途时切换到大文件 B
    fileDropHandler!(['/tmp/b.csv'])
    await flushPromises()

    // 文件 A 预检失败：界面不弹出针对 B 的过期报错，但历史记录必须保留 inputPath='/tmp/a.csv' 且 status='error'
    rejectInspectA(new Error('文件 A 磁盘读取失败'))
    await flushPromises()

    expect(wrapper.text()).not.toContain('文件 A 磁盘读取失败')
    expect(mockAppendTaskHistory).toHaveBeenCalledTimes(1)
    expect(mockAppendTaskHistory).toHaveBeenCalledWith(
      expect.objectContaining({
        module: 'inspect',
        inputPath: '/tmp/a.csv',
        status: 'error',
        summary: '文件 A 磁盘读取失败',
      }),
    )

    wrapper.unmount()
  })

  it('re-sniffs pairedDataPath when dropping a .chk file so topbar sniff matches data file instead of .chk', async () => {
    mockSniffFile
      .mockResolvedValueOnce({
        ...makeSniff('orders.csv.chk', 210),
        isChkFile: true,
        pairedDataPath: '/tmp/orders.csv',
        suggestedDelimiter: null,
      })
      .mockResolvedValueOnce({
        ...makeSniff('orders.csv', 4096),
        isChkFile: false,
        suggestedDelimiter: '|',
      })

    const wrapper = mount(App)
    await flushPromises()

    fileDropHandler!(['/tmp/orders.csv.chk'])
    await flushPromises()

    expect(mockSniffFile).toHaveBeenNthCalledWith(1, '/tmp/orders.csv.chk')
    expect(mockSniffFile).toHaveBeenNthCalledWith(2, '/tmp/orders.csv')
    // 顶栏应展示关联数据文件 orders.csv（4.00 KB），而非 orders.csv.chk（210 B）
    expect(wrapper.text()).toContain('orders.csv')
    expect(wrapper.text()).not.toContain('orders.csv.chk')
    expect(wrapper.text()).toContain('4.00 KB')

    wrapper.unmount()
  })

  it('cleans up async desktop listener immediately if component unmounts before listenFileDrop resolves', async () => {
    let resolveDropListen!: (unlisten: () => void) => void
    const unlistenSpy = vi.fn()
    mockListenFileDrop.mockReturnValueOnce(
      new Promise<() => void>((resolve) => {
        resolveDropListen = resolve
      }),
    )

    const wrapper = mount(App)
    await flushPromises()
    // 在 listenFileDrop Promise 尚未 resolve 时卸载组件
    wrapper.unmount()

    // 随后底层监听注册完成：必须立即补调 unlistenSpy 防止泄漏
    resolveDropListen(unlistenSpy)
    await flushPromises()
    expect(unlistenSpy).toHaveBeenCalledTimes(1)
  })

  it('reloads ExplorePanel preview when re-opening the exact same file path after content changes', async () => {
    mockSniffFile
      .mockResolvedValueOnce(makeSniff('same.csv', 1024))
      .mockResolvedValueOnce(makeSniff('same.csv', 2048))
    mockInspectFile.mockResolvedValue({
      fileName: 'same.csv',
      byteSize: 1024,
      lineCount: 2,
      blankLines: 0,
      sha256: 'a'.repeat(64),
      hasUtf8Bom: false,
      lineEnding: 'LF',
      invalidUtf8Lines: 0,
      formatMismatchLines: 0,
      expectedColumns: 2,
      elapsedMs: 2,
      throughputMbS: 10,
      issues: [],
      healthy: true,
    })
    mockPreviewLines
      .mockResolvedValueOnce({
        fileName: 'same.csv',
        startLine: 1,
        lines: ['id,val', '1,OLD_CONTENT_V1'],
        hasMore: false,
      })
      .mockResolvedValueOnce({
        fileName: 'same.csv',
        startLine: 1,
        lines: ['id,val', '1,NEW_CONTENT_V2'],
        hasMore: false,
      })

    const wrapper = mount(App)
    await flushPromises()

    // 1. 打开文件并切到浏览检索面板
    fileDropHandler!(['/tmp/same.csv'])
    await flushPromises()
    const exploreNavBtn = wrapper.findAll('button').find((b) => b.text().includes('浏览检索'))!
    await exploreNavBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('OLD_CONTENT_V1')
    expect(wrapper.text()).toContain('1.00 KB')

    // 2. 同路径文件内容变更后重新打开 /tmp/same.csv：顶栏大小与浏览页内容均必须刷新
    fileDropHandler!(['/tmp/same.csv'])
    await flushPromises()
    expect(wrapper.text()).toContain('2.00 KB')
    expect(wrapper.text()).toContain('NEW_CONTENT_V2')
    expect(wrapper.text()).not.toContain('OLD_CONTENT_V1')

    wrapper.unmount()
  })
})
