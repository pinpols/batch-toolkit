import type {
  McpApplyResult,
  McpConfigFormat,
  McpConfigScope,
  McpDataLevel,
  McpDoctorReport,
  McpHost,
  McpHostStatus,
  McpSetupPreview,
  McpSetupRequest,
} from '@/types/ops'

const MOCK_MCP_HOSTS: Array<[McpHost, string, McpConfigFormat, boolean, boolean, string, string]> =
  [
    ['claude-code', 'Claude Code', 'json', true, true, '/Users/demo/.claude.json', '.mcp.json'],
    ['codex', 'Codex', 'toml', true, true, '/Users/demo/.codex/config.toml', '.codex/config.toml'],
    [
      'antigravity',
      'Antigravity',
      'json',
      false,
      true,
      '/Users/demo/.gemini/config/mcp_config.json',
      '',
    ],
    ['generic-json', '通用 MCP (JSON)', 'json', false, false, '', ''],
  ]

const MOCK_MCP_BIN = '/Users/demo/.local/bin/ottok'
const mockMcpState = new Map<string, string[]>()

function mockMcpRow(host: McpHost) {
  return MOCK_MCP_HOSTS.find((r) => r[0] === host) ?? MOCK_MCP_HOSTS[0]
}

function mockMcpPath(host: McpHost, scope: McpConfigScope, projectDir: string | null): string {
  const row = mockMcpRow(host)
  if (!row[4]) return ''
  return scope === 'project' && row[3] && projectDir
    ? `${projectDir.replace(/[\\/]+$/, '')}/${row[6]}`
    : row[5]
}

function mockMcpArgs(allowDirs: string[], dataLevel: McpDataLevel): string[] {
  return [
    'mcp',
    ...allowDirs.flatMap((dir) => ['--allow-dir', dir]),
    '--data-level',
    dataLevel.toLowerCase(),
  ]
}

export function mockGetMcpHostStatuses(projectDir: string | null): McpHostStatus[] {
  return MOCK_MCP_HOSTS.map(
    ([host, displayName, format, supportsProjectScope, supportsAutoApply]) => {
      const scope: McpConfigScope = projectDir && supportsProjectScope ? 'project' : 'user'
      const configPath = mockMcpPath(host, scope, projectDir)
      const configuredArgs = configPath ? (mockMcpState.get(configPath) ?? []) : []
      const configured = configuredArgs.length > 0
      return {
        host,
        displayName,
        format,
        supportsProjectScope,
        supportsAutoApply,
        configPath,
        configExists: configured,
        configured,
        configuredCommand: configured ? MOCK_MCP_BIN : null,
        configuredArgs,
        parseError: null,
      }
    },
  )
}

export function mockPreviewMcpSetup(req: McpSetupRequest): McpSetupPreview {
  const [, , format, , supportsAutoApply] = mockMcpRow(req.host)
  const name = req.serverName?.trim() || 'ottok'
  const configPath = mockMcpPath(req.host, req.scope, req.projectDir)
  const args = mockMcpArgs(req.allowDirs, req.dataLevel)
  const snippet =
    format === 'toml'
      ? `[mcp_servers.${name}]\ncommand = ${JSON.stringify(MOCK_MCP_BIN)}\nargs = [${args.map((a) => JSON.stringify(a)).join(', ')}]\n`
      : JSON.stringify({ mcpServers: { [name]: { command: MOCK_MCP_BIN, args } } }, null, 2)
  const cliCommand =
    req.host === 'claude-code'
      ? `claude mcp add --scope ${req.scope} ${name} -- ${MOCK_MCP_BIN} ${args.join(' ')}`
      : req.host === 'codex'
        ? `codex mcp add ${name} -- ${MOCK_MCP_BIN} ${args.join(' ')}`
        : null
  const warnings =
    req.dataLevel === 'RAW'
      ? ['RAW 模式将向本地 AI 宿主返回未脱敏业务字段（凭据与令牌仍强制脱敏）。']
      : []
  return {
    host: req.host,
    scope: req.scope,
    format,
    supportsAutoApply,
    configPath,
    command: MOCK_MCP_BIN,
    args,
    snippet,
    cliCommand,
    alreadyConfigured: Boolean(configPath && mockMcpState.has(configPath)),
    warnings,
  }
}

export function mockApplyMcpSetup(req: McpSetupRequest): McpApplyResult {
  if (!mockMcpRow(req.host)[4]) {
    throw new Error('通用 MCP (JSON) 不支持自动写入，请直接复制 JSON 配置。')
  }
  const configPath = mockMcpPath(req.host, req.scope, req.projectDir)
  const existed = mockMcpState.has(configPath)
  mockMcpState.set(configPath, mockMcpArgs(req.allowDirs, req.dataLevel))
  const warnings =
    req.dataLevel === 'RAW'
      ? ['RAW 模式将向本地 AI 宿主返回未脱敏业务字段（凭据与令牌仍强制脱敏）。']
      : []
  return {
    host: req.host,
    scope: req.scope,
    configPath,
    applied: true,
    removed: false,
    backupPath: existed ? `${configPath}.20261230.bak` : null,
    message: `已写入 ${configPath}（模拟 IPC）`,
    warnings,
  }
}

export function mockUninstallMcpSetup(
  host: McpHost,
  scope: McpConfigScope,
  projectDir: string | null,
): McpApplyResult {
  if (!mockMcpRow(host)[4]) {
    throw new Error('通用 MCP (JSON) 无固定配置文件，请在目标客户端手动移除。')
  }
  const configPath = mockMcpPath(host, scope, projectDir)
  const removed = mockMcpState.delete(configPath)
  return {
    host,
    scope,
    configPath,
    applied: false,
    removed,
    backupPath: removed ? `${configPath}.20261230.bak` : null,
    message: removed ? `已从 ${configPath} 移除 ottok 配置` : '目标配置中未找到 ottok 条目',
    warnings: [],
  }
}

export function mockRunMcpDoctor(
  allowDirs: string[],
  dataLevel: McpDataLevel,
  projectDir: string | null,
): McpDoctorReport {
  const ok = allowDirs.length > 0
  return {
    ok,
    binaryPath: MOCK_MCP_BIN,
    protocolVersion: '2024-11-05',
    toolCount: 10,
    expectedToolCount: 10,
    checks: [
      { id: 'binary', label: 'ottok 可执行文件', ok: true, detail: MOCK_MCP_BIN },
      {
        id: 'allow-dirs',
        label: '授权目录可读性',
        ok,
        detail: ok ? `${allowDirs.length} 个目录可读` : '未指定授权目录',
      },
      {
        id: 'mcp-initialize',
        label: '本地 stdio MCP 握手',
        ok: true,
        detail: `2024-11-05 (${dataLevel})`,
      },
      { id: 'mcp-tools', label: '只读分析工具清单', ok: true, detail: '已注册 10/10 个只读工具' },
    ],
    hostStatuses: mockGetMcpHostStatuses(projectDir),
  }
}
