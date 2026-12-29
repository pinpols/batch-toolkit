import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import {
  PlatformTemplatesTab,
  type PlatformTemplatesTabProps,
} from '@/features/platform/PlatformTemplatesTab'
import type { PlatformFileTemplateSummary } from '@/types/toolkit'

const tpl: PlatformFileTemplateSummary = {
  id: 1,
  tenantId: 'ta',
  templateCode: 'ORDERS_TPL',
  templateName: '订单模板',
  fileFormatType: 'DELIMITED',
  delimiter: '\t',
  charset: 'UTF-8',
  headerRows: 1,
  fieldMappings: null,
  description: '日终订单',
}

function baseProps(overrides: Partial<PlatformTemplatesTabProps> = {}): PlatformTemplatesTabProps {
  return {
    items: [tpl],
    total: 30,
    pageNo: 1,
    pageSize: 15,
    hasMore: true,
    loading: false,
    keyword: '',
    onExportSchema: vi.fn(),
    onPageChange: vi.fn(),
    ...overrides,
  }
}

describe('PlatformTemplatesTab (React / M5)', () => {
  it('shows template metadata, exports schema and paginates', () => {
    const props = baseProps()
    render(<PlatformTemplatesTab {...props} />)

    expect(screen.getByText('订单模板')).toBeInTheDocument()
    expect(screen.getByText('UTF-8 · TAB')).toBeInTheDocument()
    expect(screen.getByText('共 30 条 · 第 1 / 2 页')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /上一页/ })).toBeDisabled()

    fireEvent.click(screen.getByRole('button', { name: '导出本地契约' }))
    expect(props.onExportSchema).toHaveBeenCalledWith(tpl)

    fireEvent.click(screen.getByRole('button', { name: /下一页/ }))
    expect(props.onPageChange).toHaveBeenCalledWith(2)
  })

  it('renders loading, empty search and single-page states', () => {
    const { rerender } = render(
      <PlatformTemplatesTab {...baseProps({ items: [], total: 0, loading: true })} />,
    )
    expect(screen.getByText('正在拉取平台文件模板…')).toBeInTheDocument()

    rerender(
      <PlatformTemplatesTab
        {...baseProps({ items: [], total: 0, loading: false, keyword: '不存在' })}
      />,
    )
    expect(screen.getByText('未找到匹配「不存在」的文件模板')).toBeInTheDocument()

    rerender(
      <PlatformTemplatesTab
        {...baseProps({ total: 1, hasMore: false, pageNo: 1, pageSize: 15 })}
      />,
    )
    expect(screen.getByText('共 1 条 · 第 1 / 1 页')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /下一页/ })).not.toBeInTheDocument()
  })
})
