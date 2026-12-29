import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/app/App'
import { resetRightDrawerStateForTest } from '@/hooks/useRightDrawer'
import { useTaskQueueStore } from '@/stores/taskQueue'
import type { CleanFileReport, FileInspectReport, ReconcileReport } from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  inspectFile: vi.fn(),
  cleanFile: vi.fn(),
  reconcileFiles: vi.fn(),
  maskFile: vi.fn(),
  generateMockFile: vi.fn(),
}))

vi.mock('@/lib/ipc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/ipc')>()
  return {
    ...actual,
    inspectFile: (...args: unknown[]) => mocks.inspectFile(...args),
    cleanFile: (...args: unknown[]) => mocks.cleanFile(...args),
    reconcileFiles: (...args: unknown[]) => mocks.reconcileFiles(...args),
    maskFile: (...args: unknown[]) => mocks.maskFile(...args),
    generateMockFile: (...args: unknown[]) => mocks.generateMockFile(...args),
  }
})

function inspectReportFixture(): FileInspectReport {
  return {
    fileName: 'orders-2026-12.csv',
    byteSize: 2_400_000,
    lineCount: 120_000,
    blankLines: 0,
    sha256: 'a'.repeat(64),
    hasUtf8Bom: false,
    lineEnding: 'LF',
    invalidUtf8Lines: 0,
    formatMismatchLines: 0,
    expectedColumns: 5,
    elapsedMs: 10,
    throughputMbS: 12,
    issues: [],
    healthy: true,
  }
}

function cleanReportFixture(): CleanFileReport {
  return {
    cleanPath: '/mock/orders-2026-12.clean.csv',
    badPath: '/mock/orders-2026-12.bad.csv',
    totalLines: 120_000,
    cleanLines: 119_999,
    badLines: 1,
    elapsedMs: 420,
  }
}

function reconcileReportFixture(): ReconcileReport {
  return {
    leftFile: '/mock/orders-2026-12.csv',
    rightFile: '/mock/orders-2026-12-ledger.csv',
    leftRecords: 120_000,
    rightRecords: 120_000,
    matchedCount: 119_996,
    leftOnlyCount: 1,
    rightOnlyCount: 1,
    mismatchCount: 2,
    duplicateLeftKeys: 1,
    duplicateRightKeys: 1,
    identical: false,
    keyLimitReached: false,
    elapsedMs: 860,
    exportedPath: null,
    diffs: [
      {
        kind: 'VALUE_MISMATCH',
        key: '1',
        leftLine: 2,
        rightLine: 3,
        detail: '同主键但金额差异超出容差 0.01',
      },
    ],
  }
}

describe('App M3 end-to-end chain (React)', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.style.colorScheme = ''
    resetRightDrawerStateForTest()
    useTaskQueueStore.getState().reset()
    Object.values(mocks).forEach((mock) => mock.mockReset())
    mocks.inspectFile.mockResolvedValue(inspectReportFixture())
    mocks.cleanFile.mockResolvedValue(cleanReportFixture())
    mocks.reconcileFiles.mockResolvedValue(reconcileReportFixture())
    mocks.maskFile.mockResolvedValue({
      outputPath: '/mock/out/no_header.masked.csv',
      chkPath: null,
      totalLines: 120_000,
      maskedCells: 0,
      elapsedMs: 1500,
    })
    mocks.generateMockFile.mockResolvedValue({
      outputPath: '/mock/out/mock_orders.csv',
      chkPath: '/mock/out/mock_orders.csv.chk',
      totalLines: 10000,
      injectedBadLines: 0,
      byteSize: 340_000,
      elapsedMs: 780,
    })
  })

  it('opens a file and drives transform, reconcile and mask/mock modules through real panels', async () => {
    render(<App />)

    fireEvent.click(screen.getByRole('button', { name: '打开本地文件' }))
    await waitFor(() =>
      expect(window.localStorage.getItem('ottok.recentFiles')).toContain(
        '/mock/orders-2026-12.csv',
      ),
    )
    await waitFor(() => expect(mocks.inspectFile).toHaveBeenCalledTimes(1))

    // 清洗转码：基础清洗与转码页签
    fireEvent.click(screen.getByRole('button', { name: /清洗转码/ }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('清洗转码')
    fireEvent.click(screen.getByRole('button', { name: /开始分离/ }))
    await waitFor(() => expect(mocks.cleanFile).toHaveBeenCalledTimes(1))
    expect(mocks.cleanFile.mock.calls[0][1]).toBe('/mock/orders-2026-12.csv')
    expect(await screen.findByText('合法 119,999 行')).toBeInTheDocument()

    // 离线对账：重复主键提示与金额容差参数透传
    fireEvent.click(screen.getByRole('button', { name: /离线对账/ }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('离线对账')
    fireEvent.change(screen.getByPlaceholderText('选择或粘贴右侧文件路径'), {
      target: { value: '/mock/orders-2026-12-ledger.csv' },
    })
    fireEvent.change(screen.getByLabelText('允许误差的金额列'), {
      target: { value: '3' },
    })
    fireEvent.change(screen.getByLabelText('最大允许误差'), {
      target: { value: '0.01' },
    })
    fireEvent.click(screen.getByRole('button', { name: /开始对比/ }))
    await waitFor(() => expect(mocks.reconcileFiles).toHaveBeenCalledTimes(1))
    expect(mocks.reconcileFiles.mock.calls[0][3]).toMatchObject({
      keyColumn: 0,
      amountColumn: 3,
      amountTolerance: '0.01',
      skipHeader: true,
    })
    expect(await screen.findByText('重复主键：左 1 / 右 1')).toBeInTheDocument()
    expect(screen.getAllByText('内容不一致').length).toBeGreaterThan(0)

    // 脱敏造数：无表头脱敏、零命中提醒与造数
    fireEvent.click(screen.getByRole('button', { name: /脱敏造数/ }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toContain('脱敏造数')
    fireEvent.click(screen.getByLabelText('首行为表头（跳过首行）'))
    fireEvent.click(screen.getByRole('button', { name: /开始脱敏/ }))
    await waitFor(() => expect(mocks.maskFile).toHaveBeenCalledTimes(1))
    expect(mocks.maskFile.mock.calls[0][2]).toMatchObject({ hasHeader: false })
    expect(await screen.findByText(/命中 0 个单元格/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /生成样本/ }))
    await waitFor(() => expect(mocks.generateMockFile).toHaveBeenCalledTimes(1))
    expect(mocks.generateMockFile.mock.calls[0][1]).toMatchObject({
      format: 'CSV',
      rowCount: 10000,
      delimiter: ',',
      badRowEvery: 0,
      generateChk: true,
    })
    expect(await screen.findByText(/仿真文件已生成/)).toBeInTheDocument()
  })
})
