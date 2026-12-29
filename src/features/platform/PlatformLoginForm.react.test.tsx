import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import {
  PlatformLoginForm,
  type PlatformLoginFormProps,
} from '@/features/platform/PlatformLoginForm'

function baseProps(overrides: Partial<PlatformLoginFormProps> = {}): PlatformLoginFormProps {
  return {
    submitting: false,
    hasSavedPassword: false,
    mfaChallengeId: null,
    mfaUsername: null,
    baseUrl: 'http://localhost:18080',
    username: 'admin',
    password: 'secret',
    rememberPassword: true,
    mfaCode: '',
    trustDevice: true,
    onBaseUrlChange: vi.fn(),
    onUsernameChange: vi.fn(),
    onPasswordChange: vi.fn(),
    onRememberPasswordChange: vi.fn(),
    onMfaCodeChange: vi.fn(),
    onTrustDeviceChange: vi.fn(),
    onSubmit: vi.fn(),
    onSubmitMfa: vi.fn(),
    onCancelMfa: vi.fn(),
    onClearSaved: vi.fn(),
    onRememberChange: vi.fn(),
    ...overrides,
  }
}

describe('PlatformLoginForm (React / M5)', () => {
  it('submits credentials with Enter, toggles remember choice and exposes clear saved', () => {
    const props = baseProps({ hasSavedPassword: true })
    render(<PlatformLoginForm {...props} />)

    const password = screen.getByPlaceholderText('••••••••')
    fireEvent.change(password, { target: { value: 'next-password' } })
    expect(props.onPasswordChange).toHaveBeenCalledWith('next-password')
    fireEvent.keyDown(password, { key: 'Enter' })
    expect(props.onSubmit).toHaveBeenCalledTimes(1)

    const remember = screen.getByLabelText('记住密码（系统钥匙串）')
    fireEvent.click(remember)
    expect(props.onRememberPasswordChange).toHaveBeenCalledWith(false)
    expect(props.onRememberChange).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: '清除' }))
    expect(props.onClearSaved).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: /登录连接/ }))
    expect(props.onSubmit).toHaveBeenCalledTimes(2)
  })

  it('renders MFA stage and emits verify/cancel transitions', () => {
    const props = baseProps({
      mfaChallengeId: 'chal-1',
      mfaUsername: 'mfa-admin',
      trustDevice: true,
    })
    render(<PlatformLoginForm {...props} />)

    expect(screen.getByText(/已启用多因素认证/)).toBeInTheDocument()
    expect(screen.getByText('mfa-admin')).toBeInTheDocument()
    const codeInput = screen.getByPlaceholderText('6 位数字动态码，或恢复码')
    fireEvent.change(codeInput, { target: { value: '123456' } })
    expect(props.onMfaCodeChange).toHaveBeenCalledWith('123456')
    fireEvent.keyDown(codeInput, { key: 'Enter' })
    expect(props.onSubmitMfa).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByLabelText(/信任此设备/))
    expect(props.onTrustDeviceChange).toHaveBeenCalledWith(false)

    fireEvent.click(screen.getByRole('button', { name: /完成验证/ }))
    expect(props.onSubmitMfa).toHaveBeenCalledTimes(2)
    fireEvent.click(screen.getByRole('button', { name: /返回/ }))
    expect(props.onCancelMfa).toHaveBeenCalledTimes(1)
  })
})
