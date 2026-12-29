import { useCallback, useEffect, useRef, useState } from 'react'

import { Workbench, type DroppedDirs } from '@/app/Workbench'
import { CommandPalette } from '@/components/CommandPalette'
import { QuickTipsModal } from '@/components/QuickTipsModal'
import { SettingsModal } from '@/components/SettingsModal'
import { PlatformLinkModal } from '@/features/platform/PlatformLinkModal'
import { formatPlatformUserLabel } from '@/features/platform/platformTypes'
import { WindowNavControls } from '@/components/layout/WindowNavControls'
import { WorkbenchSidebar } from '@/components/layout/WorkbenchSidebar'
import { useDesktopEvents } from '@/hooks/useDesktopEvents'
import { useNotice } from '@/hooks/useNotice'
import { useRightDrawer } from '@/hooks/useRightDrawer'
import { useTaskLifecycle } from '@/hooks/useTaskLifecycle'
import { useTheme } from '@/hooks/useTheme'
import { MODULE_ORDER, useWorkbenchPrefs } from '@/hooks/useWorkbenchPrefs'
import { runSilentUpdateCheck, useWorkbenchShortcuts } from '@/hooks/useWorkbenchShortcuts'
import {
  getPlatformStatus,
  pickLocalFile,
  revealInFolder,
  sniffFile,
  takeInitialDeepLink,
  takeInitialLaunchFile,
  takeInterruptedTasks,
} from '@/lib/ipc'
import { getDiagnosticSummary, logFrontendEvent } from '@/lib/ipcOps'
import { type TaskOutcome, useRunningModules, useRunningTasks } from '@/stores/taskQueue'
import type {
  DeepLinkPayload,
  FileSniffResult,
  InterruptedTask,
  PlatformSessionStatus,
  TaskProgress,
  WorkbenchModule,
} from '@/types/toolkit'

const EMPTY_PLATFORM_STATUS: PlatformSessionStatus = {
  connected: false,
  baseUrl: null,
  username: null,
  tenantId: null,
  authorities: [],
}

interface InitialLaunchData {
  initialFile: string | null
  recovered: InterruptedTask[]
  platformStatus: PlatformSessionStatus
  deepLink: DeepLinkPayload | null
}

/** M1 工作台根组件：组合偏好、主题、抽屉、任务队列、快捷键与桌面级事件。 */
export default function App() {
  const { isDark, setThemeMode } = useTheme()
  const {
    rightDrawerOpen,
    rightDrawerShellClass,
    rightDrawerShellStyle,
    toggleDrawer,
    clearDetail,
  } = useRightDrawer()
  const {
    activeModule,
    sidebarOpen,
    recentFiles,
    canGoBack,
    canGoForward,
    goBack,
    goForward,
    setActiveModule,
    toggleSidebar,
    recordRecentFile,
  } = useWorkbenchPrefs()
  const {
    notice,
    showNotice,
    notify,
    dismissNotice,
    clearNoticeTimer,
    resumeNoticeTimer,
    clearNoticeForModule,
    clearLastModuleNotice,
    getLastModuleNotice,
  } = useNotice()

  const runningTasks = useRunningTasks()
  const runningModules = useRunningModules()

  const [visitedModules, setVisitedModules] = useState<Set<WorkbenchModule>>(
    () => new Set([activeModule]),
  )
  const [paletteOpen, setPaletteOpen] = useState(false)
  const [tipsOpen, setTipsOpen] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [platformOpen, setPlatformOpen] = useState(false)
  const [platformStatus, setPlatformStatus] = useState<PlatformSessionStatus>(EMPTY_PLATFORM_STATUS)
  const [pendingDeepLink, setPendingDeepLink] = useState<DeepLinkPayload | null>(null)
  const [filePath, setFilePath] = useState('')
  const [fileVersion, setFileVersion] = useState(0)
  const [sniff, setSniff] = useState<FileSniffResult | null>(null)
  const [jumpTargetLine, setJumpTargetLine] = useState<number | null>(null)
  const [jumpTargetSeq, setJumpTargetSeq] = useState(0)
  const [droppedDirs, setDroppedDirs] = useState<DroppedDirs>({
    rename: '',
    sidecar: '',
    inspect: '',
  })
  const [isDragging, setIsDragging] = useState(false)
  const [fatalError, setFatalError] = useState<string | null>(null)
  const [interruptedTasks, setInterruptedTasks] = useState<InterruptedTask[]>([])

  const activeModuleRef = useRef<WorkbenchModule>(activeModule)
  const filePathRef = useRef('')
  const fileRequestSeqRef = useRef(0)
  const initialLaunchRef = useRef<Promise<InitialLaunchData> | null>(null)
  const initialAppliedRef = useRef(false)

  const setCurrentFile = useCallback((path: string) => {
    filePathRef.current = path
    setFilePath(path)
    setFileVersion((version) => version + 1)
  }, [])

  const syncModuleSideEffects = useCallback(
    (module: WorkbenchModule) => {
      setVisitedModules((prev) => (prev.has(module) ? prev : new Set([...prev, module])))
      clearDetail()
      clearNoticeForModule(module)
    },
    [clearDetail, clearNoticeForModule],
  )

  const selectModule = useCallback(
    (module: WorkbenchModule) => {
      if (activeModuleRef.current === module) return
      activeModuleRef.current = module
      syncModuleSideEffects(module)
      setActiveModule(module)
    },
    [setActiveModule, syncModuleSideEffects],
  )

  const handleGoBack = useCallback(() => {
    const next = goBack()
    if (!next) return
    activeModuleRef.current = next
    syncModuleSideEffects(next)
  }, [goBack, syncModuleSideEffects])

  const handleGoForward = useCallback(() => {
    const next = goForward()
    if (!next) return
    activeModuleRef.current = next
    syncModuleSideEffects(next)
  }, [goForward, syncModuleSideEffects])

  const applyFilePath = useCallback(
    async (nextPath: string) => {
      const seq = fileRequestSeqRef.current + 1
      fileRequestSeqRef.current = seq
      dismissNotice()
      try {
        const res = await sniffFile(nextPath)
        if (seq !== fileRequestSeqRef.current) return
        if (activeModuleRef.current === 'rename') {
          notify('info', '批量重命名仅支持拖入文件夹，请拖入目标目录。')
          return
        }
        setJumpTargetLine(null)
        if (res.isChkFile) {
          if (res.pairedDataPath) {
            const pairedPath = res.pairedDataPath
            let pairedSniff: FileSniffResult | null = null
            let pairedError: unknown = null
            try {
              const nextSniff = await sniffFile(pairedPath)
              if (seq !== fileRequestSeqRef.current) return
              pairedSniff = nextSniff
            } catch (error) {
              if (seq !== fileRequestSeqRef.current) return
              pairedError = error
            }
            selectModule('sidecar')
            setCurrentFile(pairedPath)
            setSniff(pairedSniff)
            recordRecentFile(pairedPath)
            if (pairedError !== null) {
              notify(
                'error',
                `已关联同目录数据文件 ${pairedPath}，但读取文件元数据失败：${String(pairedError)}`,
              )
            } else {
              notify('info', `已自动关联同目录数据文件：${pairedPath}`)
            }
            return
          }
          selectModule('sidecar')
        }
        setCurrentFile(nextPath)
        setSniff(res)
        recordRecentFile(nextPath)
      } catch (error) {
        if (seq !== fileRequestSeqRef.current) return
        const message = String(error)
        if (message.includes('所选路径是文件夹') || message.includes('Is a directory')) {
          const dirName = nextPath.split(/[\\/]/).filter(Boolean).pop() || nextPath
          if (activeModuleRef.current === 'rename') {
            setDroppedDirs((prev) => ({ ...prev, rename: nextPath }))
            notify('info', `已载入目录「${dirName}」`)
            return
          }
          if (activeModuleRef.current === 'sidecar') {
            setDroppedDirs((prev) => ({ ...prev, sidecar: nextPath }))
            return
          }
          if (activeModuleRef.current === 'inspect') {
            setDroppedDirs((prev) => ({ ...prev, inspect: nextPath }))
            return
          }
          setDroppedDirs((prev) => ({ ...prev, rename: nextPath }))
          showNotice({
            kind: 'info',
            message: `检测到文件夹「${dirName}」：当前模块仅支持单个文件，可用于批量重命名。`,
            targetModule: 'rename',
            actionLabel: '用于批量重命名 →',
          })
          return
        }
        notify('error', message)
      }
    },
    [dismissNotice, notify, recordRecentFile, selectModule, setCurrentFile, showNotice],
  )

  const handlePickFile = useCallback(async () => {
    try {
      const selected = await pickLocalFile()
      if (selected) await applyFilePath(selected)
    } catch (error) {
      notify('error', String(error))
    }
  }, [applyFilePath, notify])

  const clearFile = useCallback(() => {
    fileRequestSeqRef.current += 1
    setCurrentFile('')
    setSniff(null)
    setJumpTargetLine(null)
    dismissNotice()
  }, [dismissNotice, setCurrentFile])

  const handleJumpToLine = useCallback(
    (lineNumber: number) => {
      setJumpTargetLine(lineNumber)
      setJumpTargetSeq((seq) => seq + 1)
      selectModule('explore')
    },
    [selectModule],
  )

  const { historyVersion, handleTaskStart, handleTaskProgress, handleTaskEnd, handleCancelTask } =
    useTaskLifecycle({
      activeModuleRef,
      filePathRef,
      dismissNotice,
      clearLastModuleNotice,
      getLastModuleNotice,
      notify,
    })

  const handleRevealPath = useCallback(
    (path: string) => {
      void revealInFolder(path).catch((error: unknown) => notify('error', String(error)))
    },
    [notify],
  )

  const handleOpenHistoryFile = useCallback(
    (path: string, module?: WorkbenchModule) => {
      void applyFilePath(path)
      if (module && MODULE_ORDER.includes(module)) selectModule(module)
    },
    [applyFilePath, selectModule],
  )

  const handleRecoverInterrupted = useCallback(() => {
    const first = interruptedTasks[0]
    if (first?.filePath) void applyFilePath(first.filePath)
    if (first && MODULE_ORDER.includes(first.module as WorkbenchModule)) {
      selectModule(first.module as WorkbenchModule)
    }
    setInterruptedTasks([])
  }, [applyFilePath, interruptedTasks, selectModule])

  const handleFrontendError = useCallback((error: unknown) => {
    const message = error instanceof Error ? error.message : String(error)
    setFatalError(message)
    void logFrontendEvent('error', 'react', message)
  }, [])

  const handleDeepLink = useCallback((payload: DeepLinkPayload) => {
    setPendingDeepLink(payload)
    setPlatformOpen(true)
  }, [])

  const handleOpenPlatform = useCallback(() => {
    setPlatformOpen(true)
  }, [])

  const handlePlatformTaskStart = useCallback(
    (taskId: string, label: string, inputPath?: string | null) =>
      handleTaskStart('platform', taskId, label, inputPath),
    [handleTaskStart],
  )

  const handlePlatformTaskProgress = useCallback(
    (taskId: string, progress: TaskProgress) => handleTaskProgress('platform', taskId, progress),
    [handleTaskProgress],
  )

  const handlePlatformTaskEnd = useCallback(
    (taskId: string, outcome?: TaskOutcome) => handleTaskEnd('platform', taskId, outcome),
    [handleTaskEnd],
  )

  const handlePlatformNotify = useCallback(
    (kind: 'info' | 'error', message: string) => notify(kind, message, 'platform'),
    [notify],
  )

  const handlePlatformOpenLocalFile = useCallback(
    (path: string) => {
      void applyFilePath(path)
      selectModule('explore')
    },
    [applyFilePath, selectModule],
  )

  const handleMenuAction = useCallback(
    (action: string) => {
      switch (action) {
        case 'open-file':
          void handlePickFile()
          break
        case 'open-tips':
          setTipsOpen(true)
          break
        case 'open-settings':
          setSettingsOpen(true)
          break
        case 'check-update':
          runSilentUpdateCheck(notify)
          break
        case 'open-logs':
          void getDiagnosticSummary()
            .then((summary) => revealInFolder(summary.logDir))
            .catch((error: unknown) => notify('error', String(error)))
          break
        case 'command-palette':
          setPaletteOpen((open) => !open)
          break
        case 'toggle-sidebar':
          toggleSidebar()
          break
        case 'toggle-theme':
          setThemeMode(isDark ? 'light' : 'dark')
          break
        default:
          break
      }
    },
    [handlePickFile, isDark, notify, setThemeMode, toggleSidebar],
  )

  // StrictMode 下 setup -> cleanup -> setup 只消费一次初始启动文件 / 深链 / 恢复任务
  useEffect(() => {
    let disposed = false
    if (!initialLaunchRef.current) {
      initialLaunchRef.current = Promise.all([
        takeInitialLaunchFile().catch(() => null),
        takeInterruptedTasks().catch(() => [] as InterruptedTask[]),
        getPlatformStatus().catch(() => EMPTY_PLATFORM_STATUS),
        takeInitialDeepLink().catch(() => null),
      ]).then(([initialFile, recovered, status, deepLink]) => ({
        initialFile,
        recovered,
        platformStatus: status,
        deepLink,
      }))
    }
    void initialLaunchRef.current.then((data) => {
      if (disposed || initialAppliedRef.current) return
      initialAppliedRef.current = true
      setPlatformStatus(data.platformStatus)
      if (data.deepLink) {
        setPendingDeepLink(data.deepLink)
        setPlatformOpen(true)
      }
      if (data.initialFile) void applyFilePath(data.initialFile)
      if (data.recovered.length > 0) setInterruptedTasks(data.recovered)
    })
    return () => {
      disposed = true
    }
  }, [applyFilePath])

  useDesktopEvents({
    onDrop: (paths) => {
      if (paths[0]) void applyFilePath(paths[0])
    },
    onHover: setIsDragging,
    onMenuAction: handleMenuAction,
    onDeepLink: handleDeepLink,
  })

  useWorkbenchShortcuts({
    // 按 DOM 叠放从顶到底关闭：CommandPalette -> QuickTipsModal -> SettingsModal -> PlatformLinkModal -> notice
    onEscape: () => {
      if (paletteOpen) return setPaletteOpen(false)
      if (tipsOpen) return setTipsOpen(false)
      if (settingsOpen) return setSettingsOpen(false)
      if (platformOpen) return setPlatformOpen(false)
      if (notice) return dismissNotice()
    },
    onTogglePalette: () => setPaletteOpen((open) => !open),
    onPickFile: () => void handlePickFile(),
    onToggleSettings: () => setSettingsOpen((open) => !open),
    onToggleSidebar: toggleSidebar,
    onToggleRightDrawer: toggleDrawer,
    onToggleTheme: () => setThemeMode(isDark ? 'light' : 'dark'),
    onSelectModule: selectModule,
  })

  return (
    <div className="relative flex h-screen select-none overflow-hidden bg-[var(--shell)] text-[var(--foreground)]">
      <WindowNavControls
        sidebarOpen={sidebarOpen}
        canGoBack={canGoBack}
        canGoForward={canGoForward}
        onToggleSidebar={toggleSidebar}
        onGoBack={handleGoBack}
        onGoForward={handleGoForward}
        onOpenPalette={() => setPaletteOpen(true)}
      />

      <PlatformLinkModal
        open={platformOpen}
        status={platformStatus}
        currentFilePath={filePath}
        deepLink={pendingDeepLink}
        onClose={() => setPlatformOpen(false)}
        onStatusChange={setPlatformStatus}
        onOpenLocalFile={handlePlatformOpenLocalFile}
        onTaskStart={handlePlatformTaskStart}
        onTaskProgress={handlePlatformTaskProgress}
        onTaskEnd={handlePlatformTaskEnd}
        onNotify={handlePlatformNotify}
      />

      <SettingsModal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        onOpenTips={() => {
          setSettingsOpen(false)
          setTipsOpen(true)
        }}
      />
      <QuickTipsModal open={tipsOpen} onClose={() => setTipsOpen(false)} />

      <CommandPalette
        open={paletteOpen}
        isDark={isDark}
        recentFiles={recentFiles}
        onClose={() => setPaletteOpen(false)}
        onSelectModule={selectModule}
        onPickFile={() => void handlePickFile()}
        onSelectRecent={(path) => void applyFilePath(path)}
        onToggleSidebar={toggleSidebar}
        onToggleTheme={() => setThemeMode(isDark ? 'light' : 'dark')}
      />

      <div
        className={`h-full shrink-0 overflow-hidden transition-[width,opacity] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
          sidebarOpen ? 'w-52 opacity-100' : 'pointer-events-none w-0 opacity-0'
        }`}
        aria-hidden={!sidebarOpen}
      >
        <WorkbenchSidebar
          activeModule={activeModule}
          runningModules={runningModules}
          platformConnected={platformStatus.connected}
          platformUserLabel={formatPlatformUserLabel(
            platformStatus.username,
            platformStatus.tenantId,
          )}
          onSelect={selectModule}
          onOpenPlatform={handleOpenPlatform}
          onOpenSettings={() => setSettingsOpen(true)}
        />
      </div>

      <Workbench
        sidebarOpen={sidebarOpen}
        activeModule={activeModule}
        visitedModules={visitedModules}
        rightDrawerOpen={rightDrawerOpen}
        rightDrawerShellClass={rightDrawerShellClass}
        rightDrawerShellStyle={rightDrawerShellStyle}
        runningTasks={runningTasks}
        isDragging={isDragging}
        filePath={filePath}
        fileVersion={fileVersion}
        sniff={sniff}
        droppedDirs={droppedDirs}
        jumpTargetLine={jumpTargetLine}
        jumpTargetSeq={jumpTargetSeq}
        interruptedTasks={interruptedTasks}
        fatalError={fatalError}
        historyVersion={historyVersion}
        notice={notice}
        onPickFile={() => void handlePickFile()}
        onClearFile={clearFile}
        onRevealPath={handleRevealPath}
        onToggleRightDrawer={toggleDrawer}
        onSelectModule={selectModule}
        onOpenPlatform={handleOpenPlatform}
        onJumpToLine={handleJumpToLine}
        onTaskStart={handleTaskStart}
        onTaskProgress={handleTaskProgress}
        onTaskEnd={handleTaskEnd}
        onNotify={notify}
        onRecoverInterrupted={handleRecoverInterrupted}
        onDismissInterrupted={() => setInterruptedTasks([])}
        onDismissFatal={() => setFatalError(null)}
        onCancelTask={handleCancelTask}
        onDismissNotice={dismissNotice}
        onPauseNoticeTimer={clearNoticeTimer}
        onResumeNoticeTimer={resumeNoticeTimer}
        onOpenHistoryFile={handleOpenHistoryFile}
        onFrontendError={handleFrontendError}
      />
    </div>
  )
}
