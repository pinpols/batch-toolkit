import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { MCP_ALLOW_DIRS_STORAGE_KEY, McpSetupSection } from '@/components/McpSetupSection'
import type { McpHostStatus, McpSetupPreview } from '@/types/ops'

const ipcMocks = vi.hoisted(() => ({
  pickLocalDirectory: vi.fn(),
}))

const ipcOpsMocks = vi.hoisted(() => ({
  getMcpHostStatuses: vi.fn(),
  previewMcpSetup: vi.fn(),
  applyMcpSetup: vi.fn(),
  uninstallMcpSetup: vi.fn(),
  runMcpDoctor: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  pickLocalDirectory: (...args: unknown[]) => ipcMocks.pickLocalDirectory(...args),
}))

vi.mock('@/lib/ipcOps', () => ({
  getMcpHostStatuses: (...args: unknown[]) => ipcOpsMocks.getMcpHostStatuses(...args),
  previewMcpSetup: (...args: unknown[]) => ipcOpsMocks.previewMcpSetup(...args),
  applyMcpSetup: (...args: unknown[]) => ipcOpsMocks.applyMcpSetup(...args),
  uninstallMcpSetup: (...args: unknown[]) => ipcOpsMocks.uninstallMcpSetup(...args),
  runMcpDoctor: (...args: unknown[]) => ipcOpsMocks.runMcpDoctor(...args),
}))

const defaultStatuses: McpHostStatus[] = [
  {
    host: 'claude-code',
    displayName: 'Claude Code',
    format: 'json',
    supportsProjectScope: true,
    supportsAutoApply: true,
    configPath: '/Users/demo/.claude.json',
    configExists: true,
    configured: false,
    configuredCommand: null,
    configuredArgs: [],
    parseError: null,
  },
  {
    host: 'codex',
    displayName: 'Codex',
    format: 'toml',
    supportsProjectScope: true,
    supportsAutoApply: true,
    configPath: '/Users/demo/.codex/config.toml',
    configExists: false,
    configured: false,
    configuredCommand: null,
    configuredArgs: [],
    parseError: null,
  },
  {
    host: 'antigravity',
    displayName: 'Antigravity',
    format: 'json',
    supportsProjectScope: false,
    supportsAutoApply: true,
    configPath: '/Users/demo/.gemini/config/mcp_config.json',
    configExists: false,
    configured: false,
    configuredCommand: null,
    configuredArgs: [],
    parseError: null,
  },
  {
    host: 'generic-json',
    displayName: '通用 MCP (JSON)',
    format: 'json',
    supportsProjectScope: false,
    supportsAutoApply: false,
    configPath: '',
    configExists: false,
    configured: false,
    configuredCommand: null,
    configuredArgs: [],
    parseError: null,
  },
]

const installedCli = {
  platform: 'macos',
  targetDir: '/Users/demo/.local/bin',
  targetBin: '/Users/demo/.local/bin/ottok',
  installed: true,
  inPath: true,
  sourceFound: true,
}

function makePreview(overrides: Partial<McpSetupPreview> = {}): McpSetupPreview {
  return {
    host: 'claude-code',
    scope: 'user',
    format: 'json',
    supportsAutoApply: true,
    configPath: '/Users/demo/.claude.json',
    command: '/Users/demo/.local/bin/ottok',
    args: ['mcp', '--allow-dir', '/data/batch', '--data-level', 'masked'],
    snippet: '{\n  "mcpServers": {\n    "ottok": {}\n  }\n}',
    cliCommand: 'claude mcp add --transport stdio ottok -- /Users/demo/.local/bin/ottok mcp',
    alreadyConfigured: false,
    warnings: [],
    ...overrides,
  }
}

describe('McpSetupSection (React)', () => {
  const writeTextMock = vi.fn()

  beforeEach(() => {
    window.localStorage.clear()
    ipcMocks.pickLocalDirectory.mockReset()
    ipcOpsMocks.getMcpHostStatuses.mockReset().mockResolvedValue(defaultStatuses)
    ipcOpsMocks.previewMcpSetup.mockReset().mockResolvedValue(makePreview())
    ipcOpsMocks.applyMcpSetup.mockReset()
    ipcOpsMocks.uninstallMcpSetup.mockReset()
    ipcOpsMocks.runMcpDoctor.mockReset()
    writeTextMock.mockReset().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: writeTextMock },
      configurable: true,
    })
  })

  it('shows offline badge, inline CLI install when missing, and guards empty allowDirs', async () => {
    const onInstallCli = vi.fn()
    render(
      <McpSetupSection
        cliStatus={{ ...installedCli, installed: false }}
        cliBusy={false}
        onInstallCli={onInstallCli}
      />,
    )

    expect(screen.getByText(/纯本地 stdio · 零联网 · 仅只读分析/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Cursor' })).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /安装命令行/ }))
    expect(onInstallCli).toHaveBeenCalledTimes(1)

    expect(screen.getByRole('button', { name: '一键写入配置' })).toBeDisabled()
    expect(screen.getByRole('button', { name: /运行自检/ })).toBeDisabled()

    ipcMocks.pickLocalDirectory.mockResolvedValueOnce('/data/batch')
    fireEvent.click(screen.getByRole('button', { name: /添加目录/ }))

    expect(await screen.findByText('/data/batch')).toBeInTheDocument()
    expect(window.localStorage.getItem(MCP_ALLOW_DIRS_STORAGE_KEY)).toBe(
      JSON.stringify(['/data/batch']),
    )
    await waitFor(() => expect(ipcOpsMocks.previewMcpSetup).toHaveBeenCalledTimes(1))
    expect(screen.getByRole('button', { name: '一键写入配置' })).toBeEnabled()

    fireEvent.click(screen.getByRole('button', { name: '移除目录 /data/batch' }))
    expect(screen.queryByText('/data/batch')).not.toBeInTheDocument()
    expect(window.localStorage.getItem(MCP_ALLOW_DIRS_STORAGE_KEY)).toBeNull()
    expect(screen.getByRole('button', { name: '一键写入配置' })).toBeDisabled()
  })

  it('handles Antigravity user-only fallback, generic-json copy-only mode, and RAW warning', async () => {
    window.localStorage.setItem(MCP_ALLOW_DIRS_STORAGE_KEY, JSON.stringify(['/data/batch']))
    ipcOpsMocks.previewMcpSetup.mockImplementation(async (req: { host: string }) => {
      if (req.host === 'generic-json') {
        return makePreview({
          host: 'generic-json',
          supportsAutoApply: false,
          configPath: '',
          cliCommand: null,
          snippet: '{"mcpServers":{"ottok":{"command":"/Users/demo/.local/bin/ottok"}}}',
        })
      }
      if (req.host === 'antigravity') {
        return makePreview({
          host: 'antigravity',
          configPath: '/Users/demo/.gemini/config/mcp_config.json',
          cliCommand: null,
        })
      }
      return makePreview()
    })

    render(<McpSetupSection cliStatus={installedCli} cliBusy={false} onInstallCli={vi.fn()} />)
    await waitFor(() => expect(ipcOpsMocks.previewMcpSetup).toHaveBeenCalled())

    // 切到项目目录后再切 Antigravity：自动回落 user 并禁用项目目录按钮
    fireEvent.click(screen.getByRole('button', { name: '项目目录' }))
    expect(screen.getByRole('button', { name: '选择项目目录' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Antigravity' }))
    expect(screen.getByRole('button', { name: '项目目录' })).toBeDisabled()
    expect(screen.queryByRole('button', { name: '选择项目目录' })).not.toBeInTheDocument()

    // 切换到通用 MCP (JSON)：无写入/移除按钮、无路径显示、保留复制与自检
    fireEvent.click(screen.getByRole('button', { name: '通用 MCP (JSON)' }))
    expect(await screen.findByText(/Cherry Studio/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: '项目目录' })).toBeDisabled()
    expect(screen.queryByRole('button', { name: '一键写入配置' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /移除配置/ })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /复制配置/ })).toBeEnabled()
    expect(screen.getByRole('button', { name: /运行自检/ })).toBeEnabled()

    // 切换到 RAW 模式弹出醒目警告
    fireEvent.click(screen.getByRole('button', { name: '原文 (仍去凭据)' }))
    const alert = screen.getByRole('alert')
    expect(alert).toHaveTextContent(/RAW 原文模式/)
    await waitFor(() =>
      expect(ipcOpsMocks.previewMcpSetup).toHaveBeenLastCalledWith(
        expect.objectContaining({ host: 'generic-json', dataLevel: 'RAW' }),
      ),
    )
  })

  it('supports copying, applying with backup path, uninstalling, and running Doctor', async () => {
    window.localStorage.setItem(MCP_ALLOW_DIRS_STORAGE_KEY, JSON.stringify(['/data/batch']))
    ipcOpsMocks.applyMcpSetup.mockResolvedValueOnce({
      host: 'claude-code',
      scope: 'user',
      configPath: '/Users/demo/.claude.json',
      backupPath: '/Users/demo/.claude.json.20261230.bak',
      applied: true,
      removed: false,
      message: '已写入 Claude Code 配置',
      warnings: ['RAW 模式安全提示：已开启未脱敏业务字段读取。'],
    })
    ipcOpsMocks.uninstallMcpSetup.mockResolvedValueOnce({
      host: 'claude-code',
      scope: 'user',
      configPath: '/Users/demo/.claude.json',
      backupPath: '/Users/demo/.claude.json.20261230-2.bak',
      applied: false,
      removed: true,
      message: '已移除 ottok 配置',
      warnings: [],
    })
    ipcOpsMocks.runMcpDoctor.mockResolvedValueOnce({
      ok: true,
      binaryPath: '/Users/demo/.local/bin/ottok',
      protocolVersion: '2024-11-05',
      toolCount: 10,
      expectedToolCount: 10,
      checks: [
        {
          id: 'binary',
          label: 'ottok 可执行文件',
          ok: true,
          detail: '/Users/demo/.local/bin/ottok',
        },
        { id: 'tools', label: '只读分析工具清单', ok: true, detail: '10/10 就绪' },
      ],
      hostStatuses: defaultStatuses,
    })

    render(<McpSetupSection cliStatus={installedCli} cliBusy={false} onInstallCli={vi.fn()} />)
    await waitFor(() => expect(screen.getByRole('button', { name: /复制配置/ })).toBeEnabled())

    fireEvent.click(screen.getByRole('button', { name: /复制配置/ }))
    await waitFor(() => expect(writeTextMock).toHaveBeenCalledWith(makePreview().snippet))
    expect(await screen.findByText('已复制')).toBeInTheDocument()

    // 写入后刷新状态，出现备份路径和「移除配置」按钮
    const configuredStatuses = defaultStatuses.map((s) =>
      s.host === 'claude-code' ? { ...s, configured: true } : s,
    )
    ipcOpsMocks.getMcpHostStatuses.mockResolvedValueOnce(configuredStatuses)
    ipcOpsMocks.previewMcpSetup.mockResolvedValueOnce(makePreview({ alreadyConfigured: true }))

    fireEvent.click(screen.getByRole('button', { name: '一键写入配置' }))
    expect(await screen.findByText('已写入 Claude Code 配置')).toBeInTheDocument()
    expect(screen.getByText(/\/Users\/demo\/\.claude\.json\.20261230\.bak/)).toBeInTheDocument()
    expect(screen.getByText('RAW 模式安全提示：已开启未脱敏业务字段读取。')).toBeInTheDocument()

    const uninstallBtn = await screen.findByRole('button', { name: /移除配置/ })
    ipcOpsMocks.getMcpHostStatuses.mockResolvedValueOnce(defaultStatuses)
    ipcOpsMocks.previewMcpSetup.mockResolvedValueOnce(makePreview({ alreadyConfigured: false }))
    fireEvent.click(uninstallBtn)
    expect(await screen.findByText('已移除 ottok 配置')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /运行自检/ }))
    expect(await screen.findByText('自检通过')).toBeInTheDocument()
    expect(screen.getByText('只读工具 10/10')).toBeInTheDocument()
    expect(screen.getByText('MCP 2024-11-05')).toBeInTheDocument()
    expect(screen.getByText('10/10 就绪')).toBeInTheDocument()
  })

  it('ignores stale out-of-order preview responses when switching hosts rapidly', async () => {
    window.localStorage.setItem(MCP_ALLOW_DIRS_STORAGE_KEY, JSON.stringify(['/data/batch']))
    let resolveSlowClaude!: (value: McpSetupPreview) => void
    const slowClaudePromise = new Promise<McpSetupPreview>((resolve) => {
      resolveSlowClaude = resolve
    })
    ipcOpsMocks.previewMcpSetup.mockReturnValueOnce(slowClaudePromise).mockResolvedValueOnce(
      makePreview({
        host: 'codex',
        format: 'toml',
        configPath: '/Users/demo/.codex/config.toml',
        snippet: '[mcp_servers.ottok]\ncommand = "/Users/demo/.local/bin/ottok"',
      }),
    )

    render(<McpSetupSection cliStatus={installedCli} cliBusy={false} onInstallCli={vi.fn()} />)
    await waitFor(() => expect(ipcOpsMocks.previewMcpSetup).toHaveBeenCalledTimes(1))

    fireEvent.click(screen.getByRole('button', { name: 'Codex' }))
    expect(await screen.findByText(/\[mcp_servers\.ottok\]/)).toBeInTheDocument()

    // 迟到的旧 Claude Code 预览返回，绝不能覆盖当前 Codex TOML 预览
    await act(async () => {
      resolveSlowClaude(makePreview({ snippet: '{"stale":"claude"}' }))
      await Promise.resolve()
    })

    expect(screen.getByText(/\[mcp_servers\.ottok\]/)).toBeInTheDocument()
    expect(screen.queryByText(/stale/)).not.toBeInTheDocument()
  })

  it('prevents same-frame double-click re-entry and drops stale apply feedback after switching hosts', async () => {
    window.localStorage.setItem(MCP_ALLOW_DIRS_STORAGE_KEY, JSON.stringify(['/data/batch']))
    let resolveApply!: (value: {
      host: 'claude-code'
      scope: 'user'
      configPath: string
      backupPath: string | null
      applied: boolean
      removed: boolean
      message: string
      warnings: string[]
    }) => void
    const pendingApply = new Promise<{
      host: 'claude-code'
      scope: 'user'
      configPath: string
      backupPath: string | null
      applied: boolean
      removed: boolean
      message: string
      warnings: string[]
    }>((resolve) => {
      resolveApply = resolve
    })
    ipcOpsMocks.applyMcpSetup.mockReturnValue(pendingApply)

    render(<McpSetupSection cliStatus={installedCli} cliBusy={false} onInstallCli={vi.fn()} />)
    const applyBtn = await screen.findByRole('button', { name: '一键写入配置' })
    await waitFor(() => expect(applyBtn).toBeEnabled())

    // 同帧连续两次点击：受同步 ref 锁保护，只触发一次 applyMcpSetup
    fireEvent.click(applyBtn)
    fireEvent.click(applyBtn)
    expect(ipcOpsMocks.applyMcpSetup).toHaveBeenCalledTimes(1)

    // 写入尚未完成时切换到 Codex：旧 Claude Code 的写入结果不得串写到 Codex 面板
    fireEvent.click(screen.getByRole('button', { name: 'Codex' }))
    await act(async () => {
      resolveApply({
        host: 'claude-code',
        scope: 'user',
        configPath: '/Users/demo/.claude.json',
        backupPath: null,
        applied: true,
        removed: false,
        message: '旧宿主 Claude 写入成功',
        warnings: [],
      })
      await Promise.resolve()
    })

    expect(screen.queryByText('旧宿主 Claude 写入成功')).not.toBeInTheDocument()
  })

  it('refreshes preview when cliStatus updates, renders backend warnings, and ignores post-unmount resolutions', async () => {
    window.localStorage.setItem(MCP_ALLOW_DIRS_STORAGE_KEY, JSON.stringify(['/data/batch']))
    let resolveLatePreview!: (value: McpSetupPreview) => void
    const latePreview = new Promise<McpSetupPreview>((resolve) => {
      resolveLatePreview = resolve
    })
    ipcOpsMocks.previewMcpSetup
      .mockResolvedValueOnce(
        makePreview({
          warnings: ['未检测到已安装的 ottok 二进制，请先点击安装命令行。'],
        }),
      )
      .mockResolvedValueOnce(
        makePreview({
          snippet: '{"mcpServers":{"ottok":{"command":"/Users/demo/.local/bin/ottok"}}}',
          warnings: [],
        }),
      )
      .mockReturnValueOnce(latePreview)

    const { rerender, unmount } = render(
      <McpSetupSection
        cliStatus={{ ...installedCli, installed: false, targetBin: '/tmp/uninstalled/ottok' }}
        cliBusy={false}
        onInstallCli={vi.fn()}
      />,
    )

    expect(
      await screen.findByText('未检测到已安装的 ottok 二进制，请先点击安装命令行。'),
    ).toBeInTheDocument()

    // 安装 CLI 成功后 cliStatus 变化自动刷新预览，无需用户手动切控件
    rerender(<McpSetupSection cliStatus={installedCli} cliBusy={false} onInstallCli={vi.fn()} />)
    await waitFor(() => expect(ipcOpsMocks.previewMcpSetup).toHaveBeenCalledTimes(2))
    await waitFor(() =>
      expect(
        screen.queryByText('未检测到已安装的 ottok 二进制，请先点击安装命令行。'),
      ).not.toBeInTheDocument(),
    )

    // 触发第 3 次预览后立即卸载，验证延迟 resolve 不报错、不回写
    fireEvent.click(screen.getByRole('button', { name: 'Codex' }))
    await waitFor(() => expect(ipcOpsMocks.previewMcpSetup).toHaveBeenCalledTimes(3))
    unmount()
    await act(async () => {
      resolveLatePreview(makePreview({ host: 'codex' }))
      await Promise.resolve()
    })
  })

  it('preserves trailing spaces in allowDirs without trimming', async () => {
    const dirWithTrailingSpace = '/tmp/data '
    ipcMocks.pickLocalDirectory.mockResolvedValueOnce(dirWithTrailingSpace)

    const { container } = render(
      <McpSetupSection cliStatus={installedCli} cliBusy={false} onInstallCli={vi.fn()} />,
    )
    fireEvent.click(screen.getByRole('button', { name: /添加目录/ }))

    await waitFor(() =>
      expect(window.localStorage.getItem(MCP_ALLOW_DIRS_STORAGE_KEY)).toBe(
        JSON.stringify([dirWithTrailingSpace]),
      ),
    )
    await waitFor(() =>
      expect(ipcOpsMocks.previewMcpSetup).toHaveBeenCalledWith(
        expect.objectContaining({ allowDirs: [dirWithTrailingSpace] }),
      ),
    )
    const removeBtn = container.querySelector(
      `button[aria-label="移除目录 ${dirWithTrailingSpace}"]`,
    )
    expect(removeBtn).toBeInTheDocument()
  })

  it('clears previous Doctor report on config change and drops stale in-flight Doctor responses', async () => {
    window.localStorage.setItem(MCP_ALLOW_DIRS_STORAGE_KEY, JSON.stringify(['/data/batch']))
    const doctorOkReport = {
      ok: true,
      binaryPath: '/Users/demo/.local/bin/ottok',
      protocolVersion: '2024-11-05',
      toolCount: 10,
      expectedToolCount: 10,
      checks: [
        {
          id: 'binary',
          label: 'ottok 可执行文件',
          ok: true,
          detail: '/Users/demo/.local/bin/ottok',
        },
        { id: 'mcp-tools', label: '只读分析工具清单', ok: true, detail: '10/10 就绪' },
      ],
      hostStatuses: defaultStatuses,
    }
    let resolveInFlightDoctor!: (value: typeof doctorOkReport) => void
    const pendingDoctor = new Promise<typeof doctorOkReport>((resolve) => {
      resolveInFlightDoctor = resolve
    })
    ipcOpsMocks.runMcpDoctor
      .mockResolvedValueOnce(doctorOkReport)
      .mockReturnValueOnce(pendingDoctor)

    render(<McpSetupSection cliStatus={installedCli} cliBusy={false} onInstallCli={vi.fn()} />)
    await waitFor(() => expect(screen.getByRole('button', { name: /运行自检/ })).toBeEnabled())

    // 1. 自检通过后切换数据等级，旧自检报告立即清空（即使切回原等级也不复活）
    fireEvent.click(screen.getByRole('button', { name: /运行自检/ }))
    expect(await screen.findByText('自检通过')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '仅元数据' }))
    expect(screen.queryByText('自检通过')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '脱敏 (推荐)' }))
    expect(screen.queryByText('自检通过')).not.toBeInTheDocument()

    // 2. 自检请求在途期间修改授权目录，迟到的旧自检响应不得回写展示
    fireEvent.click(screen.getByRole('button', { name: /运行自检/ }))
    await waitFor(() => expect(ipcOpsMocks.runMcpDoctor).toHaveBeenCalledTimes(2))

    ipcMocks.pickLocalDirectory.mockResolvedValueOnce('/data/other')
    fireEvent.click(screen.getByRole('button', { name: /添加目录/ }))
    expect(await screen.findByText('/data/other')).toBeInTheDocument()

    await act(async () => {
      resolveInFlightDoctor(doctorOkReport)
      await Promise.resolve()
    })
    expect(screen.queryByText('自检通过')).not.toBeInTheDocument()
  })
})
