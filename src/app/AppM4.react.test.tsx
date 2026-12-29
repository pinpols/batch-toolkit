import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'

import App from '@/app/App'
import { resetRightDrawerStateForTest } from '@/hooks/useRightDrawer'
import { useTaskQueueStore } from '@/stores/taskQueue'

describe('App M4 modules (React)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.style.colorScheme = ''
    resetRightDrawerStateForTest()
    useTaskQueueStore.getState().reset()
  })

  it('routes recipe, log and rename panels and keeps form state across module switches', () => {
    const { container } = render(<App />)

    fireEvent.click(screen.getByRole('button', { name: /流程编排/ }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('流程编排')
    expect(screen.getByText('一键多步自动处理')).toBeInTheDocument()
    expect(container.querySelector('[data-module-panel="recipe"]')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: /大日志分析/ }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('大日志分析')
    expect(screen.getByRole('button', { name: /开始单遍流式诊断/ })).toBeInTheDocument()
    expect(container.querySelector('[data-module-panel="logOps"]')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: /批量重命名/ }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('批量重命名')
    expect(screen.getByText('尚未选择目录')).toBeInTheDocument()
    const templateInput = screen.getByPlaceholderText('例如 PAY_{date}_{seq:03}')
    fireEvent.change(templateInput, { target: { value: 'PAY_{date}' } })
    expect(templateInput).toHaveValue('PAY_{date}')

    fireEvent.click(screen.getByRole('button', { name: /流程编排/ }))
    fireEvent.click(screen.getByRole('button', { name: /批量重命名/ }))
    expect(screen.getByPlaceholderText('例如 PAY_{date}_{seq:03}')).toHaveValue('PAY_{date}')
    expect(screen.queryByText(/当前为 M1 工作台外壳与任务队列迁移占位/)).not.toBeInTheDocument()
  })
})
