import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import { pickLocalDirectory } from '@/lib/ipc'
import {
  applyMcpSetup,
  getMcpHostStatuses,
  previewMcpSetup,
  runMcpDoctor,
  uninstallMcpSetup,
} from '@/lib/ipcOps'
import type {
  McpApplyResult,
  McpConfigScope,
  McpDataLevel,
  McpDoctorReport,
  McpHost,
  McpHostStatus,
  McpSetupPreview,
} from '@/types/ops'
import type { CliInstallStatus } from '@/types/toolkit'

export const MCP_ALLOW_DIRS_STORAGE_KEY = 'ottok.mcp.allowDirs'

export const MCP_HOST_OPTIONS: ReadonlyArray<{
  id: McpHost
  label: string
  supportsProject: boolean
  supportsAutoApply: boolean
}> = [
  { id: 'claude-code', label: 'Claude Code', supportsProject: true, supportsAutoApply: true },
  { id: 'codex', label: 'Codex', supportsProject: true, supportsAutoApply: true },
  { id: 'antigravity', label: 'Antigravity', supportsProject: false, supportsAutoApply: true },
  {
    id: 'generic-json',
    label: '通用 MCP (JSON)',
    supportsProject: false,
    supportsAutoApply: false,
  },
]

export interface McpFeedback {
  kind: 'info' | 'error'
  text: string
  backupPath?: string | null
  warnings?: string[]
}

function loadStoredAllowDirs(): string[] {
  try {
    const raw = window.localStorage.getItem(MCP_ALLOW_DIRS_STORAGE_KEY)
    const parsed: unknown = raw ? JSON.parse(raw) : []
    if (!Array.isArray(parsed)) return []
    return Array.from(
      new Set(parsed.filter((v): v is string => typeof v === 'string' && v.length > 0)),
    )
  } catch {
    return []
  }
}

/** 管理桌面端 MCP 离线配置向导的状态持久化、并发锁、卸载隔离预览与 Doctor 自检。 */
export function useMcpSetup(cliStatus: CliInstallStatus | null) {
  const [allowDirs, setAllowDirs] = useState<string[]>(loadStoredAllowDirs)
  const [dataLevel, setDataLevel] = useState<McpDataLevel>('MASKED')
  const [host, setHost] = useState<McpHost>('claude-code')
  const [scope, setScope] = useState<McpConfigScope>('user')
  const [projectDir, setProjectDir] = useState<string | null>(null)
  const [hostStatuses, setHostStatuses] = useState<McpHostStatus[]>([])
  const [previewState, setPreviewState] = useState<{
    key: string
    data: McpSetupPreview | null
    error: string | null
  }>({ key: '', data: null, error: null })
  const [applyBusy, setApplyBusy] = useState(false)
  const [feedback, setFeedback] = useState<McpFeedback | null>(null)
  const [copiedTarget, setCopiedTarget] = useState<'snippet' | 'cli' | null>(null)
  const [doctorBusyKey, setDoctorBusyKey] = useState<string | null>(null)
  const [doctorState, setDoctorState] = useState<{
    key: string
    report: McpDoctorReport | null
    error: string | null
  }>({ key: '', report: null, error: null })
  const [previewNonce, setPreviewNonce] = useState(0)

  const mountedRef = useRef(true)
  const statusSeqRef = useRef(0)
  const previewSeqRef = useRef(0)
  const doctorSeqRef = useRef(0)
  const mutationSeqRef = useRef(0)
  const applyLockRef = useRef(false)
  const doctorLockRef = useRef(false)
  const copyTimerRef = useRef<number | null>(null)

  const selectedMeta = MCP_HOST_OPTIONS.find((item) => item.id === host) ?? MCP_HOST_OPTIONS[0]
  const selectedStatus = hostStatuses.find((item) => item.host === host) ?? null
  const supportsProject = selectedStatus
    ? selectedStatus.supportsProjectScope
    : selectedMeta.supportsProject
  const effectiveScope: McpConfigScope = supportsProject ? scope : 'user'
  const effectiveProjectDir = effectiveScope === 'project' ? projectDir : null
  const readyForConfig =
    allowDirs.length > 0 && (effectiveScope === 'user' || Boolean(effectiveProjectDir))

  const cliInstalled = cliStatus?.installed ?? null
  const cliTargetBin = cliStatus?.targetBin ?? null
  const doctorConfigKey = JSON.stringify({
    allowDirs,
    dataLevel,
    projectDir: effectiveProjectDir,
    cliInstalled,
    cliTargetBin,
  })
  const [prevDoctorConfigKey, setPrevDoctorConfigKey] = useState(doctorConfigKey)
  if (prevDoctorConfigKey !== doctorConfigKey) {
    setPrevDoctorConfigKey(doctorConfigKey)
    setDoctorState({ key: '', report: null, error: null })
    setDoctorBusyKey(null)
  }
  const doctorReport = doctorState.key === doctorConfigKey ? doctorState.report : null
  const doctorError = doctorState.key === doctorConfigKey ? doctorState.error : null
  const doctorBusy = doctorBusyKey === doctorConfigKey

  const requestKey = readyForConfig
    ? JSON.stringify({
        host,
        scope: effectiveScope,
        projectDir: effectiveProjectDir,
        allowDirs,
        dataLevel,
        cliInstalled,
        cliTargetBin,
        previewNonce,
      })
    : ''
  const preview = readyForConfig && previewState.key === requestKey ? previewState.data : null
  const previewError = readyForConfig && previewState.key === requestKey ? previewState.error : null
  const previewLoading = readyForConfig && previewState.key !== requestKey
  const supportsAutoApply =
    preview?.supportsAutoApply ??
    (selectedStatus ? selectedStatus.supportsAutoApply : selectedMeta.supportsAutoApply)
  const isCurrentConfigured =
    supportsAutoApply && Boolean(selectedStatus?.configured || preview?.alreadyConfigured)

  const hostRef = useRef(host)
  const scopeRef = useRef(effectiveScope)
  const projectDirRef = useRef(effectiveProjectDir)
  const doctorConfigKeyRef = useRef(doctorConfigKey)

  useLayoutEffect(() => {
    hostRef.current = host
    scopeRef.current = effectiveScope
    projectDirRef.current = effectiveProjectDir
    doctorConfigKeyRef.current = doctorConfigKey
  }, [doctorConfigKey, effectiveProjectDir, effectiveScope, host])

  useEffect(
    () => () => {
      doctorSeqRef.current += 1
      doctorLockRef.current = false
    },
    [doctorConfigKey],
  )

  useEffect(() => {
    mountedRef.current = true
    const statusSeq = statusSeqRef
    const previewSeq = previewSeqRef
    const doctorSeq = doctorSeqRef
    const mutationSeq = mutationSeqRef
    return () => {
      mountedRef.current = false
      statusSeq.current += 1
      previewSeq.current += 1
      doctorSeq.current += 1
      mutationSeq.current += 1
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current)
        copyTimerRef.current = null
      }
    }
  }, [])

  const refreshHostStatuses = useCallback(async (dir: string | null) => {
    const seq = ++statusSeqRef.current
    try {
      const list = await getMcpHostStatuses(dir)
      if (mountedRef.current && seq === statusSeqRef.current) setHostStatuses(list)
    } catch {
      if (mountedRef.current && seq === statusSeqRef.current) setHostStatuses([])
    }
  }, [])

  useEffect(() => {
    try {
      if (allowDirs.length === 0) window.localStorage.removeItem(MCP_ALLOW_DIRS_STORAGE_KEY)
      else window.localStorage.setItem(MCP_ALLOW_DIRS_STORAGE_KEY, JSON.stringify(allowDirs))
    } catch {
      // 忽略受限存储环境
    }
  }, [allowDirs])

  useEffect(() => {
    const seq = ++statusSeqRef.current
    void getMcpHostStatuses(effectiveProjectDir)
      .then((list) => {
        if (mountedRef.current && seq === statusSeqRef.current) setHostStatuses(list)
      })
      .catch(() => {
        if (mountedRef.current && seq === statusSeqRef.current) setHostStatuses([])
      })
    return () => {
      statusSeqRef.current += 1
    }
  }, [effectiveProjectDir])

  useEffect(() => {
    const seq = ++previewSeqRef.current
    if (!readyForConfig)
      return () => {
        previewSeqRef.current += 1
      }
    const key = requestKey
    void previewMcpSetup({
      host,
      scope: effectiveScope,
      projectDir: effectiveProjectDir,
      allowDirs,
      dataLevel,
      serverName: 'ottok',
    })
      .then((res) => {
        if (mountedRef.current && seq === previewSeqRef.current) {
          setPreviewState({ key, data: res, error: null })
        }
      })
      .catch((error: unknown) => {
        if (mountedRef.current && seq === previewSeqRef.current) {
          setPreviewState({
            key,
            data: null,
            error: error instanceof Error ? error.message : String(error),
          })
        }
      })
    return () => {
      previewSeqRef.current += 1
    }
  }, [allowDirs, dataLevel, effectiveProjectDir, effectiveScope, host, readyForConfig, requestKey])

  function selectHost(nextHost: McpHost) {
    mutationSeqRef.current += 1
    setHost(nextHost)
    setFeedback(null)
    if (!MCP_HOST_OPTIONS.find((item) => item.id === nextHost)?.supportsProject) setScope('user')
  }

  function selectScope(nextScope: McpConfigScope) {
    mutationSeqRef.current += 1
    setScope(nextScope)
    setFeedback(null)
  }

  async function addAllowDir() {
    const dir = await pickLocalDirectory()
    if (!mountedRef.current || !dir) return
    setAllowDirs((prev) => (prev.includes(dir) ? prev : [...prev, dir]))
    setFeedback(null)
  }

  function removeAllowDir(dir: string) {
    setAllowDirs((prev) => prev.filter((item) => item !== dir))
    setFeedback(null)
  }

  async function pickProjectDir() {
    const dir = await pickLocalDirectory()
    if (mountedRef.current && dir) {
      mutationSeqRef.current += 1
      setProjectDir(dir)
      setFeedback(null)
    }
  }

  async function copyText(text: string, target: 'snippet' | 'cli') {
    try {
      await navigator.clipboard.writeText(text)
      if (!mountedRef.current) return
      setCopiedTarget(target)
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
      copyTimerRef.current = window.setTimeout(() => {
        if (mountedRef.current) setCopiedTarget(null)
        copyTimerRef.current = null
      }, 1800)
    } catch {
      // 剪贴板不可用时静默
    }
  }

  async function runConfigMutation(action: () => Promise<McpApplyResult>) {
    if (applyLockRef.current) return
    applyLockRef.current = true
    const reqHost = hostRef.current
    const reqScope = scopeRef.current
    const seq = ++mutationSeqRef.current
    setApplyBusy(true)
    setFeedback(null)
    try {
      const res = await action()
      if (!mountedRef.current) return
      if (
        seq === mutationSeqRef.current &&
        hostRef.current === reqHost &&
        scopeRef.current === reqScope
      ) {
        setFeedback({
          kind: 'info',
          text: res.message,
          backupPath: res.backupPath,
          warnings: res.warnings,
        })
      }
      await refreshHostStatuses(projectDirRef.current)
      if (mountedRef.current) setPreviewNonce((prev) => prev + 1)
    } catch (error) {
      if (
        mountedRef.current &&
        seq === mutationSeqRef.current &&
        hostRef.current === reqHost &&
        scopeRef.current === reqScope
      ) {
        setFeedback({ kind: 'error', text: error instanceof Error ? error.message : String(error) })
      }
    } finally {
      applyLockRef.current = false
      if (mountedRef.current) setApplyBusy(false)
    }
  }

  function applyConfig() {
    if (!readyForConfig || !supportsAutoApply) return
    return runConfigMutation(() =>
      applyMcpSetup({
        host,
        scope: effectiveScope,
        projectDir: effectiveProjectDir,
        allowDirs,
        dataLevel,
        serverName: 'ottok',
      }),
    )
  }

  function uninstallConfig() {
    if (!supportsAutoApply) return
    return runConfigMutation(() => uninstallMcpSetup(host, effectiveScope, effectiveProjectDir))
  }

  async function runDoctor() {
    if (allowDirs.length === 0 || doctorLockRef.current) return
    doctorLockRef.current = true
    const seq = ++doctorSeqRef.current
    const reqDoctorKey = doctorConfigKeyRef.current
    const reqProjectDir = projectDirRef.current
    const statusSeqAtStart = statusSeqRef.current
    setDoctorBusyKey(reqDoctorKey)
    setDoctorState({ key: '', report: null, error: null })
    try {
      const report = await runMcpDoctor(allowDirs, dataLevel, reqProjectDir)
      if (
        !mountedRef.current ||
        seq !== doctorSeqRef.current ||
        doctorConfigKeyRef.current !== reqDoctorKey
      ) {
        return
      }
      setDoctorState({ key: reqDoctorKey, report, error: null })
      if (
        report.hostStatuses.length > 0 &&
        statusSeqAtStart === statusSeqRef.current &&
        projectDirRef.current === reqProjectDir
      ) {
        setHostStatuses(report.hostStatuses)
      }
    } catch (error) {
      if (
        !mountedRef.current ||
        seq !== doctorSeqRef.current ||
        doctorConfigKeyRef.current !== reqDoctorKey
      ) {
        return
      }
      setDoctorState({
        key: reqDoctorKey,
        report: null,
        error: error instanceof Error ? error.message : String(error),
      })
    } finally {
      if (seq === doctorSeqRef.current) {
        doctorLockRef.current = false
        if (mountedRef.current) setDoctorBusyKey(null)
      }
    }
  }

  return {
    allowDirs,
    dataLevel,
    setDataLevel,
    host,
    selectHost,
    selectedMeta,
    effectiveScope,
    setScope: selectScope,
    supportsProject,
    supportsAutoApply,
    projectDir,
    effectiveProjectDir,
    hostStatuses,
    selectedStatus,
    preview,
    previewLoading,
    previewError,
    readyForConfig,
    isCurrentConfigured,
    applyBusy,
    feedback,
    copiedTarget,
    doctorBusy,
    doctorReport,
    doctorError,
    addAllowDir,
    removeAllowDir,
    pickProjectDir,
    copyText,
    applyConfig,
    uninstallConfig,
    runDoctor,
  }
}
