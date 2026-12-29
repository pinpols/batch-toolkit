import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import {
  PlatformTransferTabs,
  type PlatformTransferTabsProps,
} from '@/features/platform/PlatformTransferTabs'

function baseProps(overrides: Partial<PlatformTransferTabsProps> = {}): PlatformTransferTabsProps {
  return {
    mode: 'upload',
    currentFilePath: '/tmp/orders.csv',
    channels: [
      { id: 1, channelCode: 'CH1', channelName: '主通道' },
      { id: 2, channelCode: 'CH2', channelName: '备通道' },
    ],
    targets: [
      {
        tenantId: 'ta',
        calendarCode: 'DAILY',
        workflowDefinitionId: 1,
        workflowCode: 'WF',
        workflowName: '日终',
        fileGroupCode: 'GRP_INBOUND',
      },
    ],
    submitting: false,
    channelCode: 'CH1',
    resumeFileId: '',
    confirmArrival: true,
    errorFileId: '',
    onChannelCodeChange: vi.fn(),
    onResumeFileIdChange: vi.fn(),
    onConfirmArrivalChange: vi.fn(),
    onErrorFileIdChange: vi.fn(),
    onStartUpload: vi.fn(),
    onDownloadErrors: vi.fn(),
    ...overrides,
  }
}

describe('PlatformTransferTabs (React / M5)', () => {
  it('supports channel select, resume fileId, arrival confirmation and upload start', () => {
    const props = baseProps()
    render(<PlatformTransferTabs {...props} />)

    expect(screen.getByText('/tmp/orders.csv')).toBeInTheDocument()
    expect(screen.getByText('已配置到达组目标：GRP_INBOUND')).toBeInTheDocument()
    expect((screen.getByRole('combobox') as HTMLSelectElement).value).toBe('CH1')

    fireEvent.change(screen.getByRole('combobox'), { target: { value: 'CH2' } })
    expect(props.onChannelCodeChange).toHaveBeenCalledWith('CH2')

    fireEvent.change(screen.getByPlaceholderText('首次上传留空'), {
      target: { value: '42' },
    })
    expect(props.onResumeFileIdChange).toHaveBeenCalledWith('42')

    fireEvent.click(screen.getByLabelText(/全部分片合并完成后自动调用/))
    expect(props.onConfirmArrivalChange).toHaveBeenCalledWith(false)

    fireEvent.click(screen.getByRole('button', { name: /开始 4 MiB 流式分片直投/ }))
    expect(props.onStartUpload).toHaveBeenCalledTimes(1)
  })

  it('falls back to free text channel input and disables upload without a file', () => {
    const props = baseProps({ channels: [], currentFilePath: '', channelCode: '' })
    render(<PlatformTransferTabs {...props} />)
    expect(screen.getByPlaceholderText('如 SFTP_INBOUND_01')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /开始 4 MiB 流式分片直投/ })).toBeDisabled()
  })

  it('renders error download mode and triggers by click or Enter', () => {
    const props = baseProps({ mode: 'errors', submitting: false })
    render(<PlatformTransferTabs {...props} />)

    const input = screen.getByPlaceholderText('例如 1024')
    fireEvent.change(input, { target: { value: '99' } })
    expect(props.onErrorFileIdChange).toHaveBeenCalledWith('99')
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(props.onDownloadErrors).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: /拉取并打开排障/ }))
    expect(props.onDownloadErrors).toHaveBeenCalledTimes(2)
  })
})
