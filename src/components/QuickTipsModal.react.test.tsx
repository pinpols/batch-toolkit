import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { QuickTipsModal } from '@/components/QuickTipsModal'

describe('QuickTipsModal (React)', () => {
  it('stays closed when open is false', () => {
    render(<QuickTipsModal open={false} onClose={vi.fn()} />)
    expect(screen.queryByText('快捷键与命令')).not.toBeInTheDocument()
  })

  it('switches platform command tabs and copies command text', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    })
    const onClose = vi.fn()
    render(<QuickTipsModal open onClose={onClose} />)

    expect(screen.getByText('快捷键与命令')).toBeInTheDocument()
    expect(screen.getByText('xattr -cr /Applications/OttoK.app')).toBeInTheDocument()
    expect(screen.queryByText(/OttoK_\*_x64-setup\.exe/)).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Windows' }))
    expect(screen.getByText(/OttoK_\*_x64-setup\.exe/)).toBeInTheDocument()
    expect(screen.queryByText('xattr -cr /Applications/OttoK.app')).not.toBeInTheDocument()

    const copyButtons = screen.getAllByRole('button', { name: /复制/ })
    fireEvent.click(copyButtons[0])
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining('OttoK_*_x64-setup.exe'))

    fireEvent.click(screen.getByRole('button', { name: '关闭速查' }))
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})
