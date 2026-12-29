import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { ErrorBoundary } from '@/app/ErrorBoundary'

function ThrowingPanel({ shouldThrow }: { shouldThrow: boolean }) {
  if (shouldThrow) throw new Error('面板渲染失败')
  return <div>面板已恢复</div>
}

describe('ErrorBoundary (React)', () => {
  it('captures panel render errors and allows retry', () => {
    const onError = vi.fn()
    // 屏蔽 React 对测试中预期异常的 console.error 噪音
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { rerender } = render(
      <ErrorBoundary moduleTitle="文件预检" onError={onError}>
        <ThrowingPanel shouldThrow />
      </ErrorBoundary>,
    )

    expect(screen.getByRole('alert').textContent).toContain('文件预检渲染异常')
    expect(screen.getByText('面板渲染失败')).toBeInTheDocument()
    expect(onError).toHaveBeenCalledTimes(1)
    expect(onError.mock.calls[0][0]).toBeInstanceOf(Error)

    rerender(
      <ErrorBoundary moduleTitle="文件预检" onError={onError}>
        <ThrowingPanel shouldThrow={false} />
      </ErrorBoundary>,
    )
    fireEvent.click(screen.getByRole('button', { name: '重试渲染' }))
    expect(screen.getByText('面板已恢复')).toBeInTheDocument()
    errorSpy.mockRestore()
  })
})
