import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import SettingsModal from './SettingsModal.vue'

const cleanupLocalDataMock = vi.fn()
const getCliInstallStatusMock = vi.fn()

vi.mock('@/lib/ipc', () => ({
  getCliInstallStatus: (...args: unknown[]) => getCliInstallStatusMock(...args),
  installCli: vi.fn(),
  uninstallCli: vi.fn(),
  revealInFolder: vi.fn(),
  syncWindowTheme: vi.fn(),
}))

vi.mock('@/lib/ipcOps', () => ({
  checkAppUpdate: vi.fn(),
  getDiagnosticSummary: vi.fn(),
  cleanupLocalData: (...args: unknown[]) => cleanupLocalDataMock(...args),
}))

describe('SettingsModal', () => {
  it('requires two-step confirmation before cleaning local data and uninstalling CLI', async () => {
    getCliInstallStatusMock.mockResolvedValue({
      platform: 'macos',
      targetDir: '/Users/demo/.local/bin',
      targetBin: '/Users/demo/.local/bin/ottok',
      installed: true,
      inPath: true,
      sourceFound: true,
    })
    cleanupLocalDataMock.mockResolvedValueOnce({
      dataDir: '/Users/demo/.ottok',
      logDir: '/Users/demo/.ottok/logs',
      removedFiles: ['/Users/demo/.ottok/history.jsonl'],
      cliUninstalled: true,
      platform: 'macos',
      message:
        '已清理 1 项本地状态与日志文件，并已卸载 ottok 命令行及 PATH 配置；现在可将 OttoK.app 拖入废纸篓完成卸载。',
    })

    const wrapper = mount(SettingsModal, {
      props: { open: true },
    })
    await flushPromises()

    // 第一步点击仅展开确认条，不直接触发清理
    const openBtn = wrapper.findAll('button').find((b) => b.text().includes('清理全部本地数据'))
    expect(openBtn).toBeDefined()
    await openBtn!.trigger('click')
    expect(cleanupLocalDataMock).not.toHaveBeenCalled()

    // 第二步点击确认清理后调用 IPC 并展示卸载指引
    const confirmBtn = wrapper.findAll('button').find((b) => b.text().includes('确认清理'))
    expect(confirmBtn).toBeDefined()
    await confirmBtn!.trigger('click')
    await flushPromises()

    expect(cleanupLocalDataMock).toHaveBeenCalledWith(true)
    expect(wrapper.text()).toContain('拖入废纸篓完成卸载')
  })
})
