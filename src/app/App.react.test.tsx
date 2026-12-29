import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'

import App from '@/app/App'
import { resetRightDrawerStateForTest } from '@/hooks/useRightDrawer'
import { useTaskQueueStore } from '@/stores/taskQueue'
import type { TaskHistoryRecord } from '@/types/toolkit'

describe('App shell (React) integration', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.style.colorScheme = ''
    resetRightDrawerStateForTest()
    useTaskQueueStore.getState().reset()
  })

  it('lazily mounts visited module panels, keeps instances alive, and hides inactive panels', () => {
    const { container } = render(<App />)

    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('文件预检')
    const inspectPanel = container.querySelector('[data-module-panel="inspect"]') as HTMLElement
    expect(inspectPanel).toBeTruthy()
    expect(inspectPanel.hidden).toBe(false)
    expect(inspectPanel.getAttribute('aria-hidden')).toBe('false')
    expect(container.querySelector('[data-module-panel="sidecar"]')).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: /清单验签/ }))

    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('清单验签')
    const sidecarPanel = container.querySelector('[data-module-panel="sidecar"]') as HTMLElement
    expect(sidecarPanel).toBeTruthy()
    expect(sidecarPanel.hidden).toBe(false)
    expect(inspectPanel.hidden).toBe(true)
    expect(inspectPanel.getAttribute('aria-hidden')).toBe('true')
    expect(inspectPanel.hasAttribute('inert')).toBe(true)

    fireEvent.click(screen.getByRole('button', { name: /文件预检/ }))

    const inspectPanelAfter = container.querySelector(
      '[data-module-panel="inspect"]',
    ) as HTMLElement
    expect(inspectPanelAfter).toBe(inspectPanel)
    expect(inspectPanelAfter.hidden).toBe(false)
    expect(inspectPanelAfter.hasAttribute('inert')).toBe(false)
    expect(sidecarPanel.hidden).toBe(true)
  })

  it('supports module/sidebar/theme shortcuts, input guarding, palette and escape priority', async () => {
    const { container } = render(<App />)

    fireEvent.keyDown(window, { key: '5', metaKey: true })
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('离线对账')

    // 文本输入内不误触 ⌘B 收起侧栏
    const input = document.createElement('input')
    document.body.appendChild(input)
    input.focus()
    fireEvent.keyDown(input, { key: 'b', metaKey: true })
    expect(screen.getByRole('button', { name: '收起侧栏' })).toBeInTheDocument()
    fireEvent.keyDown(window, { key: 'b', metaKey: true })
    expect(screen.getByRole('button', { name: '展开侧栏' })).toBeInTheDocument()
    input.remove()
    // 恢复侧栏展开，后续断言侧栏内平台入口
    fireEvent.keyDown(window, { key: 'b', metaKey: true })
    expect(screen.getByRole('button', { name: '收起侧栏' })).toBeInTheDocument()

    // 三态主题快捷键切换并在根节点与存储间保持一致
    const initiallyDark = document.documentElement.classList.contains('dark')
    fireEvent.keyDown(window, { key: 'd', metaKey: true, shiftKey: true })
    expect(window.localStorage.getItem('batch-toolkit.theme')).toBe(
      initiallyDark ? 'light' : 'dark',
    )
    expect(document.documentElement.classList.contains('dark')).toBe(!initiallyDark)
    fireEvent.keyDown(window, { key: 'd', metaKey: true, shiftKey: true })
    expect(window.localStorage.getItem('batch-toolkit.theme')).toBe(
      initiallyDark ? 'dark' : 'light',
    )

    // 命令面板：⌘K 打开、筛选并执行
    fireEvent.keyDown(window, { key: 'k', metaKey: true })
    const paletteInput = await screen.findByPlaceholderText(/搜索功能/)
    expect(paletteInput).toHaveFocus()
    fireEvent.change(paletteInput, { target: { value: '批量重命名' } })
    fireEvent.keyDown(paletteInput, { key: 'Enter' })
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('批量重命名')
    expect(screen.queryByPlaceholderText(/搜索功能/)).not.toBeInTheDocument()

    // 平台弹窗（底层）与设置弹窗（顶层）叠加时，Esc 按 DOM 叠放顺序先关闭顶层设置弹窗，再关闭底层平台弹窗
    fireEvent.click(screen.getByRole('button', { name: 'OtterFlow 平台' }))
    expect(screen.getByRole('button', { name: /登录连接/ })).toBeInTheDocument()

    fireEvent.keyDown(window, { key: ',', metaKey: true })
    expect(screen.getByRole('button', { name: '关闭设置' })).toBeInTheDocument()
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.queryByRole('button', { name: '关闭设置' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /登录连接/ })).toBeInTheDocument()
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.queryByRole('button', { name: /登录连接/ })).not.toBeInTheDocument()

    // 设置 → 快捷键速查，Esc 关闭速查
    fireEvent.keyDown(window, { key: ',', metaKey: true })
    fireEvent.click(screen.getByRole('button', { name: '查看' }))
    expect(screen.getByText('快捷键与命令')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '关闭设置' })).not.toBeInTheDocument()
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.queryByText('快捷键与命令')).not.toBeInTheDocument()

    // 点击遮罩关闭设置弹窗
    fireEvent.keyDown(window, { key: ',', metaKey: true })
    const overlay = screen
      .getByRole('button', { name: '关闭设置' })
      .closest('.fixed.inset-0') as HTMLElement
    fireEvent.mouseDown(overlay)
    expect(screen.queryByRole('button', { name: '关闭设置' })).not.toBeInTheDocument()
    expect(container.querySelector('[data-module-panel="reconcile"]')).toBeTruthy()
  })

  it('hydrates persisted module/sidebar/theme preferences on launch', () => {
    window.localStorage.setItem(
      'ottok.uiPrefs',
      JSON.stringify({ activeModule: 'logOps', sidebarOpen: false }),
    )
    window.localStorage.setItem('batch-toolkit.theme', 'dark')

    const { container } = render(<App />)

    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('大日志分析')
    expect(document.documentElement.classList.contains('dark')).toBe(true)
    expect(window.localStorage.getItem('batch-toolkit.theme')).toBe('dark')

    const sidebarShell = container.querySelector('aside')?.parentElement
    expect(sidebarShell).toHaveAttribute('aria-hidden', 'true')
    expect(screen.getByRole('button', { name: '展开侧栏' })).toBeInTheDocument()
  })

  it('opens, sniffs and clears a file, updating recent files and empty state', async () => {
    const { container } = render(<App />)

    // 未打开文件时与 Vue 基线一致：不显示全局空态横幅，由面板自身禁用操作入口
    expect(screen.getByRole('button', { name: /开始预检/ })).toBeDisabled()
    expect(container.querySelector('img[alt="OttoK 空态引导"]')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))

    await waitFor(() =>
      expect(JSON.parse(window.localStorage.getItem('ottok.recentFiles') ?? '[]')).toContain(
        '/mock/orders-2026-12.csv',
      ),
    )
    expect(container.textContent).toContain('orders-2026-12.csv')

    const clearButton = container.querySelector('button[title="关闭当前文件"]') as HTMLElement
    expect(clearButton).toBeTruthy()
    fireEvent.click(clearButton)
    await waitFor(() => expect(screen.getByRole('button', { name: /开始预检/ })).toBeDisabled())
    expect(container.textContent).not.toContain('orders-2026-12.csv')

    fireEvent.click(screen.getByRole('button', { name: /脱敏造数/ }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('脱敏造数')
  })

  it('runs two interleaved mock IPC tasks, cancels one, and completes the other with history', async () => {
    const { container } = render(<App />)

    fireEvent.click(await screen.findByRole('button', { name: /启动两个交错任务/ }))
    expect((await screen.findAllByText(/模拟任务 A/)).length).toBeGreaterThan(0)
    expect(screen.getAllByText(/模拟任务 B/).length).toBeGreaterThan(0)

    // 等待第一个进度回调后再取消任务 A
    await waitFor(
      () => {
        expect(
          container.querySelector('[data-module-panel="inspect"]')?.getAttribute('data-busy'),
        ).toBe('true')
      },
      { timeout: 2000 },
    )
    const cancelA = await screen.findByRole('button', { name: /取消任务 A/ })
    fireEvent.click(cancelA)
    await waitFor(
      () => expect(screen.queryByRole('button', { name: /取消任务 A/ })).not.toBeInTheDocument(),
      { timeout: 2000 },
    )

    // 任务 B 不受影响，继续完成
    await waitFor(
      () => {
        const raw = window.localStorage.getItem('ottok.mock.taskHistory')
        const records = raw ? (JSON.parse(raw) as TaskHistoryRecord[]) : []
        expect(records).toHaveLength(2)
      },
      { timeout: 6000 },
    )

    const records = JSON.parse(
      window.localStorage.getItem('ottok.mock.taskHistory') ?? '[]',
    ) as TaskHistoryRecord[]
    const recordA = records.find((item) => item.label.includes('模拟任务 A'))
    const recordB = records.find((item) => item.label.includes('模拟任务 B'))
    expect(recordA?.status).toBe('cancelled')
    expect(recordA?.summary).toContain('取消')
    expect(recordB?.status).toBe('success')
    expect(recordB?.outputPath).toBe('/mock/out/orders-b-masked.csv')

    expect(
      await screen.findByText(/「脱敏造数」正在流式执行多列脱敏（模拟任务 B）…已完成/),
    ).toBeInTheDocument()

    // 打开右侧活动栏可看到两条历史记录
    fireEvent.click(screen.getByRole('button', { name: '打开任务活动栏' }))
    expect((await screen.findAllByText(/流式预检大文件（模拟任务 A）/)).length).toBeGreaterThan(0)
    expect(screen.getAllByText(/流式执行多列脱敏（模拟任务 B）/).length).toBeGreaterThan(0)
  }, 15000)

  it('closes only CommandPalette on Escape without dismissing an underlying modal', async () => {
    render(<App />)

    // 先打开设置弹窗，再按 ⌘K 叠开命令面板
    fireEvent.keyDown(window, { key: ',', metaKey: true })
    expect(await screen.findByText(/通用设置|外观主题/)).toBeInTheDocument()

    fireEvent.keyDown(window, { key: 'k', metaKey: true })
    const paletteInput = await screen.findByPlaceholderText(/搜索功能、快捷操作/)
    expect(paletteInput).toBeInTheDocument()

    // 按一次 Esc：仅关闭命令面板，底层设置弹窗保持打开
    fireEvent.keyDown(paletteInput, { key: 'Escape' })
    await waitFor(() =>
      expect(screen.queryByPlaceholderText(/搜索功能、快捷操作/)).not.toBeInTheDocument(),
    )
    expect(screen.getByText(/通用设置|外观主题/)).toBeInTheDocument()
  })

  it('snapshots inputPath at task start so switching files mid-task does not corrupt task history', async () => {
    const { container } = render(<App />)

    // 打开文件 A 并等待小文件自动预检释放 inspect 槽位，再启动交错模拟任务（任务 B 在 1.2s 后完成）
    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))
    await waitFor(() => expect(container.textContent).toContain('orders-2026-12.csv'))
    await waitFor(
      () =>
        expect(container.querySelector('[data-module-panel="inspect"]')).toHaveAttribute(
          'data-busy',
          'false',
        ),
      { timeout: 6000 },
    )

    fireEvent.click(await screen.findByRole('button', { name: /启动两个交错任务/ }))
    expect((await screen.findAllByText(/模拟任务 A/)).length).toBeGreaterThan(0)

    // 任务仍在运行时立刻关闭/清空当前文件
    const clearButton = container.querySelector('button[title="关闭当前文件"]') as HTMLElement
    expect(clearButton).toBeTruthy()
    fireEvent.click(clearButton)
    await waitFor(() => expect(container.textContent).not.toContain('orders-2026-12.csv'))

    // 等待两个任务落盘后，历史记录中的 inputPath 仍应是启动时锁定的文件 A 路径（而非 null）
    await waitFor(
      () => {
        const raw = window.localStorage.getItem('ottok.mock.taskHistory')
        const records = raw ? (JSON.parse(raw) as TaskHistoryRecord[]) : []
        expect(records.length).toBeGreaterThanOrEqual(2)
        const taskB = records.find((item) => item.label.includes('模拟任务 B'))
        expect(taskB?.inputPath).toBe('/mock/orders-2026-12.csv')
      },
      { timeout: 6000 },
    )
  }, 15000)
})
