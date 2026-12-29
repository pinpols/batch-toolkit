import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { CommandPalette } from '@/components/CommandPalette'

function renderPalette(overrides: Partial<React.ComponentProps<typeof CommandPalette>> = {}) {
  const props: React.ComponentProps<typeof CommandPalette> = {
    open: true,
    isDark: false,
    recentFiles: ['/data/orders.csv', '/data/customers.csv'],
    onClose: vi.fn(),
    onSelectModule: vi.fn(),
    onPickFile: vi.fn(),
    onSelectRecent: vi.fn(),
    onToggleSidebar: vi.fn(),
    onToggleTheme: vi.fn(),
    ...overrides,
  }
  const utils = render(<CommandPalette {...props} />)
  return { props, ...utils }
}

describe('CommandPalette (React)', () => {
  it('renders module, quick action and recent-file commands when open', () => {
    const { props } = renderPalette()
    expect(screen.getByText('文件预检')).toBeInTheDocument()
    expect(screen.getByText('切换为暗黑模式')).toBeInTheDocument()
    expect(screen.getByText('orders.csv')).toBeInTheDocument()
    expect(screen.getByText('/data/orders.csv')).toBeInTheDocument()

    fireEvent.click(screen.getByText('清单验签'))
    expect(props.onClose).toHaveBeenCalledTimes(1)
    expect(props.onSelectModule).toHaveBeenCalledWith('sidecar')
  })

  it('renders nothing while closed and supports keyboard navigation, filtering and escape', () => {
    const closed = renderPalette({ open: false })
    expect(screen.queryByPlaceholderText(/搜索功能/)).not.toBeInTheDocument()
    closed.unmount()

    const { props } = renderPalette()
    const input = screen.getByPlaceholderText(/搜索功能/)
    expect(input).toHaveFocus()

    fireEvent.change(input, { target: { value: '脱敏' } })
    expect(screen.getByText('脱敏造数')).toBeInTheDocument()
    expect(screen.queryByText('文件预检')).not.toBeInTheDocument()

    fireEvent.keyDown(input, { key: 'Enter' })
    expect(props.onSelectModule).toHaveBeenCalledWith('maskMock')
    expect(props.onClose).toHaveBeenCalledTimes(1)

    fireEvent.keyDown(input, { key: 'Escape' })
    expect(props.onClose).toHaveBeenCalledTimes(2)
  })

  it('cycles active item with arrow keys and shows empty state when no command matches', () => {
    const { props } = renderPalette()
    const input = screen.getByPlaceholderText(/搜索功能/)

    fireEvent.keyDown(input, { key: 'ArrowDown' })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(props.onSelectModule).toHaveBeenCalledWith('sidecar')

    fireEvent.change(input, { target: { value: 'no-such-command-xyz' } })
    expect(screen.getByText('没有找到匹配的命令或文件')).toBeInTheDocument()

    fireEvent.keyDown(input, { key: 'ArrowDown' })
    fireEvent.keyDown(input, { key: 'Enter' })
  })

  it('runs recent file and quick action callbacks, and closes on backdrop click', () => {
    const { props, container } = renderPalette()
    fireEvent.click(screen.getByText('customers.csv'))
    expect(props.onSelectRecent).toHaveBeenCalledWith('/data/customers.csv')
    expect(props.onClose).toHaveBeenCalledTimes(1)

    const input = screen.getByPlaceholderText(/搜索功能/)
    fireEvent.change(input, { target: { value: '打开本地文件' } })
    fireEvent.click(screen.getByText('打开本地文件'))
    expect(props.onPickFile).toHaveBeenCalledTimes(1)

    fireEvent.mouseDown(container.firstElementChild as HTMLElement)
    expect(props.onClose).toHaveBeenCalled()
  })
})
