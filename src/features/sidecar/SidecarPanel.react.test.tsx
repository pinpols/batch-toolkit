import { StrictMode } from 'react'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { SidecarPanel, type SidecarPanelProps } from '@/features/sidecar/SidecarPanel'
import type { ChkManifest, ChkVerifyResult, DirectoryChkVerifyReport } from '@/types/toolkit'

const mocks = vi.hoisted(() => ({
  generateChk: vi.fn(),
  verifyChk: vi.fn(),
  verifyDirectoryChk: vi.fn(),
  pickLocalDirectory: vi.fn(),
  pickSavePath: vi.fn(),
  writeTextFile: vi.fn(),
}))

vi.mock('@/lib/ipc', () => ({
  generateChk: (...args: unknown[]) => mocks.generateChk(...args),
  verifyChk: (...args: unknown[]) => mocks.verifyChk(...args),
  verifyDirectoryChk: (...args: unknown[]) => mocks.verifyDirectoryChk(...args),
  pickLocalDirectory: (...args: unknown[]) => mocks.pickLocalDirectory(...args),
  pickSavePath: (...args: unknown[]) => mocks.pickSavePath(...args),
  writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

function manifestFixture(overrides: Partial<ChkManifest> = {}): ChkManifest {
  return {
    schemaVersion: 'file-sidecar-manifest-v1',
    fileName: 'orders.csv',
    sizeBytes: 1024,
    checksumType: 'SHA-256',
    checksumValue: 'a'.repeat(64),
    checksumScope: 'RAW_OBJECT',
    bizDate: '2026-12-29',
    batchNo: 'B-001',
    recordCount: 4,
    ...overrides,
  }
}

function verifyFixture(valid: boolean): ChkVerifyResult {
  const expected = manifestFixture()
  return {
    valid,
    chkPath: '/tmp/orders.csv.chk',
    expected,
    actual: valid
      ? expected
      : {
          ...expected,
          checksumValue: 'f'.repeat(64),
          sizeBytes: expected.sizeBytes + 1,
        },
    mismatches: valid
      ? []
      : ['SHA-256 摘要不一致（样例文件在生成清单后已被篡改）', '文件大小不一致'],
  }
}

function dirReportFixture(): DirectoryChkVerifyReport {
  return {
    directory: '/mock/dir',
    totalFiles: 2,
    verifiedCount: 2,
    missingChkCount: 0,
    failedCount: 0,
    allVerified: true,
    items: [
      {
        fileName: 'orders.csv',
        filePath: '/mock/dir/orders.csv',
        chkPath: '/mock/dir/orders.csv.chk',
        status: 'VERIFIED',
        sizeBytes: 1024,
        detail: 'SHA-256、字节数与记录数一致',
      },
      {
        fileName: 'customers.csv',
        filePath: '/mock/dir/customers.csv',
        chkPath: '/mock/dir/customers.csv.chk',
        status: 'VERIFIED',
        sizeBytes: 2048,
        detail: 'SHA-256、字节数与记录数一致',
      },
    ],
  }
}

function baseProps(overrides: Partial<SidecarPanelProps> = {}): SidecarPanelProps {
  return {
    filePath: '/tmp/orders.csv',
    busy: false,
    onTaskStart: vi.fn(),
    onTaskProgress: vi.fn(),
    onTaskEnd: vi.fn(),
    onNotify: vi.fn(),
    ...overrides,
  }
}

describe('SidecarPanel (React)', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset())
  })

  it('generates an inbound manifest, verifies valid data, then fails after tampering', async () => {
    mocks.generateChk.mockResolvedValue(['/tmp/orders.csv.chk', manifestFixture()])
    mocks.verifyChk
      .mockResolvedValueOnce(verifyFixture(true))
      .mockResolvedValueOnce(verifyFixture(false))
    const props = baseProps()
    render(<SidecarPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /生成 \.chk/ }))
    await waitFor(() => expect(mocks.generateChk).toHaveBeenCalledTimes(1))
    expect(mocks.generateChk.mock.calls[0][0]).toBe('chk-gen-test')
    expect(mocks.generateChk.mock.calls[0][1]).toBe('/tmp/orders.csv')
    expect(mocks.generateChk.mock.calls[0][2]).toEqual({
      schemaVersion: 'file-sidecar-manifest-v1',
      bizDate: null,
      batchNo: null,
      fileGroupCode: null,
      tenantId: null,
    })
    await waitFor(() => expect(screen.getByText('已生成的 .chk 清单内容')).toBeInTheDocument())
    expect(props.onTaskStart).toHaveBeenCalledWith(
      'chk-gen-test',
      '正在流式计算 SHA-256 并生成 .chk…',
      '/tmp/orders.csv',
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('chk-gen-test', {
      status: 'success',
      summary: '已生成合规 file-sidecar-manifest-v1：/tmp/orders.csv.chk',
      outputPath: '/tmp/orders.csv.chk',
    })

    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(screen.getByText('校验通过')).toBeInTheDocument())
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '验签通过：SHA-256、字节数、文件名与记录数全部一致',
    )

    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(screen.getByText('校验不通过')).toBeInTheDocument())
    await waitFor(() =>
      expect(props.onNotify).toHaveBeenCalledWith(
        'error',
        expect.stringContaining('SHA-256 摘要不一致'),
      ),
    )
    expect(screen.getByText(`SHA-256: ${'f'.repeat(64)}`)).toBeInTheDocument()
    expect(mocks.verifyChk).toHaveBeenCalledTimes(2)
  })

  it('auto-verifies a dropped directory once and exports the arrival summary', async () => {
    mocks.verifyDirectoryChk.mockResolvedValue(dirReportFixture())
    mocks.pickSavePath.mockResolvedValue('/tmp/arrival-group-summary.json')
    mocks.writeTextFile.mockResolvedValue(undefined)
    const props = baseProps({ droppedDir: '/mock/dir' })
    render(
      <StrictMode>
        <SidecarPanel {...props} />
      </StrictMode>,
    )

    await waitFor(() => expect(mocks.verifyDirectoryChk).toHaveBeenCalledTimes(1))
    expect(mocks.verifyDirectoryChk).toHaveBeenCalledWith('chk-dir-test', '/mock/dir')
    await waitFor(() => expect(screen.getByText('全部校验通过')).toBeInTheDocument())
    expect(screen.getByText('customers.csv')).toBeInTheDocument()
    expect(props.onTaskEnd).toHaveBeenCalledWith('chk-dir-test', {
      status: 'success',
      summary: '目录核验完成：共 2 个文件，通过 2，缺失 .chk 0，失败 0',
    })
    expect(props.onNotify).toHaveBeenCalledWith(
      'info',
      '目录核验完成：共 2 个文件，通过 2，缺失 .chk 0，失败 0',
    )

    fireEvent.click(screen.getByRole('button', { name: /导出清单摘要/ }))
    await waitFor(() => expect(mocks.writeTextFile).toHaveBeenCalledTimes(1))
    const [target, content] = mocks.writeTextFile.mock.calls[0] as [string, string]
    expect(target).toBe('/tmp/arrival-group-summary.json')
    const parsed = JSON.parse(content) as Record<string, unknown>
    expect(parsed.summaryVersion).toBe('arrival-group-summary-v1')
    expect(parsed.directory).toBe('/mock/dir')
    expect(typeof parsed.exportedAt).toBe('string')
  })

  it('clears stale single-file verification result immediately when switching files', async () => {
    mocks.verifyChk.mockResolvedValueOnce({
      valid: true,
      chkPath: '/tmp/a.csv.chk',
      expected: manifestFixture(),
      actual: manifestFixture(),
      mismatches: [],
    })
    const props = baseProps({ filePath: '/tmp/a.csv' })
    const { rerender } = render(<SidecarPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(screen.getByText('校验通过')).toBeInTheDocument())

    rerender(<SidecarPanel {...props} filePath="/tmp/b.csv" />)
    expect(screen.queryByText('校验通过')).not.toBeInTheDocument()
  })

  it('does not resurrect stale verify result or accept late verify response after A -> B -> A round-trip', async () => {
    let resolveLateVerify!: (value: ChkVerifyResult) => void
    const lateVerifyPromise = new Promise<ChkVerifyResult>((resolve) => {
      resolveLateVerify = resolve
    })
    mocks.verifyChk
      .mockResolvedValueOnce({
        valid: true,
        chkPath: '/tmp/a.csv.chk',
        expected: manifestFixture(),
        actual: manifestFixture(),
        mismatches: [],
      })
      .mockReturnValueOnce(lateVerifyPromise)
    const props = baseProps({ filePath: '/tmp/a.csv' })
    const { rerender } = render(<SidecarPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(screen.getByText('校验通过')).toBeInTheDocument())

    // A -> B -> A 后旧验签结果不能重新出现
    rerender(<SidecarPanel {...props} filePath="/tmp/b.csv" />)
    rerender(<SidecarPanel {...props} filePath="/tmp/a.csv" />)
    expect(screen.queryByText('校验通过')).not.toBeInTheDocument()

    // 在 A 上发起验签，期间 A -> B -> A，第一次 A 的迟到响应必须丢弃
    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(mocks.verifyChk).toHaveBeenCalledTimes(2))
    rerender(<SidecarPanel {...props} filePath="/tmp/b.csv" />)
    rerender(<SidecarPanel {...props} filePath="/tmp/a.csv" />)

    resolveLateVerify({
      valid: true,
      chkPath: '/tmp/a.csv.chk',
      expected: manifestFixture(),
      actual: manifestFixture(),
      mismatches: [],
    })
    await Promise.resolve()
    await Promise.resolve()
    expect(screen.queryByText('校验通过')).not.toBeInTheDocument()
  })

  it('clears previous verification result immediately when re-running verify fails on the same file', async () => {
    mocks.verifyChk
      .mockResolvedValueOnce({
        valid: true,
        chkPath: '/tmp/a.csv.chk',
        expected: manifestFixture(),
        actual: manifestFixture(),
        mismatches: [],
      })
      .mockRejectedValueOnce(new Error('读取 .chk 失败'))

    const props = baseProps({ filePath: '/tmp/a.csv' })
    render(<SidecarPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(screen.getByText('校验通过')).toBeInTheDocument())

    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(mocks.verifyChk).toHaveBeenCalledTimes(2))
    expect(screen.queryByText('校验通过')).not.toBeInTheDocument()
  })

  it('distinguishes same-size single-byte SHA-256 tamper matching core ChkVerifyResult wire contract', async () => {
    const validSha = 'dd58eda442395ffd38664584e90c16c4b5ef8ab19a29d8fcde7f99ac1ec957db'
    const tamperedSha = 'ace9c1ea2f965c249575e9fa9acc0e1ceac602cfc5f52f573194ce20708f1c70'
    const expected = manifestFixture({
      fileName: 'pilot_orders.csv',
      sizeBytes: 2644,
      checksumValue: validSha,
      bizDate: '2026-12-30',
      batchNo: 'PILOT-001',
      recordCount: 51,
    })
    mocks.verifyChk.mockResolvedValueOnce({
      valid: false,
      chkPath: '/tmp/tampered/pilot_orders.csv.chk',
      expected,
      actual: { ...expected, checksumValue: tamperedSha },
      mismatches: [`checksumValue(SHA-256) 不一致: expected=${validSha}, actual=${tamperedSha}`],
    })

    const props = baseProps({ filePath: '/tmp/tampered/pilot_orders.csv' })
    render(<SidecarPanel {...props} />)

    fireEvent.click(screen.getByRole('button', { name: /核验 \.chk/ }))
    await waitFor(() => expect(screen.getByText('校验不通过')).toBeInTheDocument())
    expect(screen.getByText(`SHA-256: ${validSha}`)).toBeInTheDocument()
    const actualShaEl = screen.getByText(`SHA-256: ${tamperedSha}`)
    expect(actualShaEl).toBeInTheDocument()
    expect(actualShaEl.className).toContain('text-[var(--destructive)]')
    expect(props.onNotify).toHaveBeenCalledWith(
      'error',
      `验签失败：checksumValue(SHA-256) 不一致: expected=${validSha}, actual=${tamperedSha}`,
    )
    expect(props.onTaskEnd).toHaveBeenCalledWith('chk-verify-test', {
      status: 'error',
      summary: `验签失败：checksumValue(SHA-256) 不一致: expected=${validSha}, actual=${tamperedSha}`,
    })
  })
})
