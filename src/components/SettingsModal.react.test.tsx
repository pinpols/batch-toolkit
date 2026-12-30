import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { SettingsModal } from '@/components/SettingsModal'

const ipcMocks = vi.hoisted(() => ({
  getCliInstallStatus: vi.fn(),
  installCli: vi.fn(),
  uninstallCli: vi.fn(),
  revealInFolder: vi.fn(),
  syncWindowTheme: vi.fn(),
  pickLocalDirectory: vi.fn(),
}))

const ipcOpsMocks = vi.hoisted(() => ({
  checkAppUpdate: vi.fn(),
  getDiagnosticSummary: vi.fn(),
  cleanupLocalData: vi.fn(),
  getMcpHostStatuses: vi.fn(),
  previewMcpSetup: vi.fn(),
  applyMcpSetup: vi.fn(),
  uninstallMcpSetup: vi.fn(),
  runMcpDoctor: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  getCliInstallStatus: (...args: unknown[]) => ipcMocks.getCliInstallStatus(...args),
  installCli: (...args: unknown[]) => ipcMocks.installCli(...args),
  uninstallCli: (...args: unknown[]) => ipcMocks.uninstallCli(...args),
  revealInFolder: (...args: unknown[]) => ipcMocks.revealInFolder(...args),
  syncWindowTheme: (...args: unknown[]) => ipcMocks.syncWindowTheme(...args),
  pickLocalDirectory: (...args: unknown[]) => ipcMocks.pickLocalDirectory(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  checkAppUpdate: (...args: unknown[]) => ipcOpsMocks.checkAppUpdate(...args),
  getDiagnosticSummary: (...args: unknown[]) => ipcOpsMocks.getDiagnosticSummary(...args),
  cleanupLocalData: (...args: unknown[]) => ipcOpsMocks.cleanupLocalData(...args),
  getMcpHostStatuses: (...args: unknown[]) => ipcOpsMocks.getMcpHostStatuses(...args),
  previewMcpSetup: (...args: unknown[]) => ipcOpsMocks.previewMcpSetup(...args),
  applyMcpSetup: (...args: unknown[]) => ipcOpsMocks.applyMcpSetup(...args),
  uninstallMcpSetup: (...args: unknown[]) => ipcOpsMocks.uninstallMcpSetup(...args),
  runMcpDoctor: (...args: unknown[]) => ipcOpsMocks.runMcpDoctor(...args),
}))

const installedStatus = {
  platform: 'macos',
  targetDir: '/Users/demo/.local/bin',
  targetBin: '/Users/demo/.local/bin/ottok',
  installed: true,
  inPath: true,
  sourceFound: true,
}

const cleanupReport = {
  dataDir: '/Users/demo/.ottok',
  logDir: '/Users/demo/.ottok/logs',
  removedFiles: ['/Users/demo/.ottok/history.jsonl'],
  cliUninstalled: true,
  platform: 'macos',
  message:
    '已清理 1 项本地状态与日志文件，并已卸载 ottok 命令行及 PATH 配置；现在可将 OttoK.app 拖入废纸篓完成卸载。',
}

describe('SettingsModal (React)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    window.localStorage.setItem('batch-toolkit.theme', 'dark')
    ipcMocks.getCliInstallStatus.mockReset().mockResolvedValue(installedStatus)
    ipcMocks.installCli.mockReset()
    ipcMocks.uninstallCli.mockReset()
    ipcMocks.revealInFolder.mockReset().mockResolvedValue(undefined)
    ipcMocks.syncWindowTheme.mockReset().mockResolvedValue(undefined)
    ipcMocks.pickLocalDirectory.mockReset().mockResolvedValue(null)
    ipcOpsMocks.checkAppUpdate.mockReset()
    ipcOpsMocks.getDiagnosticSummary.mockReset()
    ipcOpsMocks.cleanupLocalData.mockReset().mockResolvedValue(cleanupReport)
    ipcOpsMocks.getMcpHostStatuses.mockReset().mockResolvedValue([])
    ipcOpsMocks.previewMcpSetup.mockReset().mockResolvedValue({
      host: 'claude-code',
      scope: 'user',
      format: 'json',
      supportsAutoApply: true,
      configPath: '/Users/demo/.claude.json',
      command: '/Users/demo/.local/bin/ottok',
      args: ['mcp', '--allow-dir', '/data/orders', '--data-level', 'masked'],
      snippet: '{"mcpServers":{"ottok":{}}}',
      cliCommand: null,
      alreadyConfigured: false,
      warnings: [],
    })
    ipcOpsMocks.applyMcpSetup.mockReset()
    ipcOpsMocks.uninstallMcpSetup.mockReset()
    ipcOpsMocks.runMcpDoctor.mockReset()
  })

  it('requires two-step confirmation before cleaning local data and uninstalling CLI', async () => {
    const { container } = render(<SettingsModal open onClose={vi.fn()} onOpenTips={vi.fn()} />)
    await waitFor(() => expect(ipcMocks.getCliInstallStatus).toHaveBeenCalled())

    fireEvent.click(screen.getByRole('button', { name: /清理数据/ }))
    expect(ipcOpsMocks.cleanupLocalData).not.toHaveBeenCalled()
    expect(screen.getByText(/确认清空本机 OttoK 配置与日志/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /确认清理/ }))
    await waitFor(() => expect(ipcOpsMocks.cleanupLocalData).toHaveBeenCalledWith(true))

    expect(await screen.findByText(/拖入废纸篓完成卸载/)).toBeInTheDocument()
    expect(window.localStorage.length).toBe(0)
    expect(container.textContent).not.toContain('确认清空本机 OttoK 配置与日志')
  })

  it('allows cancelling the confirmation and honours the CLI checkbox', async () => {
    render(<SettingsModal open onClose={vi.fn()} onOpenTips={vi.fn()} />)
    await waitFor(() => expect(ipcMocks.getCliInstallStatus).toHaveBeenCalled())

    fireEvent.click(screen.getByRole('button', { name: /清理数据/ }))
    fireEvent.click(screen.getByRole('button', { name: '取消' }))
    expect(screen.queryByText(/确认清空本机 OttoK 配置与日志/)).not.toBeInTheDocument()
    expect(ipcOpsMocks.cleanupLocalData).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('checkbox'))
    fireEvent.click(screen.getByRole('button', { name: /清理数据/ }))
    fireEvent.click(screen.getByRole('button', { name: /确认清理/ }))
    await waitFor(() => expect(ipcOpsMocks.cleanupLocalData).toHaveBeenCalledWith(false))
  })

  it('installs and uninstalls the CLI and displays feedback', async () => {
    ipcMocks.getCliInstallStatus
      .mockReset()
      .mockResolvedValueOnce({ ...installedStatus, installed: false, inPath: false })
      .mockResolvedValue({ ...installedStatus, installed: false, inPath: false })
    ipcMocks.installCli.mockResolvedValue({
      installed: true,
      targetBin: '/Users/demo/.local/bin/ottok',
      pathUpdated: true,
      message: '安装成功提示',
    })

    render(<SettingsModal open onClose={vi.fn()} onOpenTips={vi.fn()} />)
    const installButton = await screen.findByRole('button', { name: /安装命令行/ })
    fireEvent.click(installButton)

    expect(await screen.findByText('安装成功提示')).toBeInTheDocument()
    expect(ipcMocks.installCli).toHaveBeenCalledTimes(1)
  })

  it('runs update checks, switches theme and opens tips from settings', async () => {
    ipcOpsMocks.checkAppUpdate.mockResolvedValue({
      currentVersion: '0.1.0',
      latestVersion: '0.2.0',
      hasUpdate: true,
      releaseUrl: 'https://example.test/release',
      notes: '新版本说明',
    })
    const onOpenTips = vi.fn()
    render(<SettingsModal open onClose={vi.fn()} onOpenTips={onOpenTips} />)

    fireEvent.click(screen.getByRole('button', { name: /检查更新/ }))
    expect(await screen.findByText('v0.2.0')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /前往下载/ })).toHaveAttribute(
      'href',
      'https://example.test/release',
    )

    fireEvent.click(screen.getByRole('button', { name: /明亮/ }))
    expect(window.localStorage.getItem('batch-toolkit.theme')).toBe('light')
    expect(document.documentElement.classList.contains('dark')).toBe(false)

    fireEvent.click(screen.getByRole('button', { name: '查看' }))
    expect(onOpenTips).toHaveBeenCalledTimes(1)
  })

  it('switches to AI 接入 (MCP) tab and clears stored MCP allowDirs on local data cleanup', async () => {
    window.localStorage.setItem('ottok.mcp.allowDirs', JSON.stringify(['/data/orders']))
    render(<SettingsModal open onClose={vi.fn()} onOpenTips={vi.fn()} />)
    await waitFor(() => expect(ipcMocks.getCliInstallStatus).toHaveBeenCalled())

    // 默认选中常规设置，可切换到 AI 接入 (MCP)
    expect(screen.getByRole('tab', { name: '常规设置' })).toHaveAttribute('aria-selected', 'true')
    fireEvent.click(screen.getByRole('tab', { name: 'AI 接入 (MCP)' }))
    expect(await screen.findByText(/纯本地 stdio · 零联网 · 仅只读分析/)).toBeInTheDocument()
    expect(screen.getByText('/data/orders')).toBeInTheDocument()

    // 切回常规设置并确认清理本地数据后，MCP 授权目录缓存同步清空
    fireEvent.click(screen.getByRole('tab', { name: '常规设置' }))
    fireEvent.click(screen.getByRole('button', { name: /清理数据/ }))
    fireEvent.click(screen.getByRole('button', { name: /确认清理/ }))
    await waitFor(() => expect(ipcOpsMocks.cleanupLocalData).toHaveBeenCalledWith(true))
    expect(window.localStorage.getItem('ottok.mcp.allowDirs')).toBeNull()

    fireEvent.click(screen.getByRole('tab', { name: 'AI 接入 (MCP)' }))
    expect(screen.queryByText('/data/orders')).not.toBeInTheDocument()
  })
})
