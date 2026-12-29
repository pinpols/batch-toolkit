import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { CronToolsCard } from '@/features/recipe/CronToolsCard'

describe('CronToolsCard (React)', () => {
  it('evaluates cron presets and reports invalid expressions offline', () => {
    render(<CronToolsCard />)

    expect(screen.getByText('Cron 定时推演')).toBeInTheDocument()
    expect(screen.getByText('每天 2 点 30 分 触发')).toBeInTheDocument()
    expect(screen.getAllByText(/^#\d+$/)).toHaveLength(4)

    fireEvent.click(screen.getByRole('button', { name: '每 15 分钟' }))
    expect(screen.getByPlaceholderText('例如 0 30 2 * * ?')).toHaveValue('0 */15 * * * ?')
    expect(screen.getByText('每天 每小时 每隔 15 分钟 触发')).toBeInTheDocument()

    fireEvent.change(screen.getByPlaceholderText('例如 0 30 2 * * ?'), {
      target: { value: 'not-a-cron' },
    })
    expect(
      screen.getByText(
        '请输入 5 位标准 Cron（分 时 日 月 周）或 6 位 Spring Cron（秒 分 时 日 月 周）',
      ),
    ).toBeInTheDocument()
    expect(screen.queryAllByText(/^#\d+$/)).toHaveLength(0)
  })

  it('detects cross-midnight overlaps, adds windows and keeps at least one window', () => {
    render(<CronToolsCard />)

    expect(screen.getByText('1 处重叠')).toBeInTheDocument()
    expect(
      screen.getByText('「日终清算入库」与「对账核对作业」重叠 01:00 ~ 01:30（30 分钟）'),
    ).toBeInTheDocument()

    fireEvent.change(screen.getAllByLabelText('结束时间')[0], { target: { value: '02:00' } })
    expect(
      screen.getByText('「日终清算入库」与「对账核对作业」重叠 01:00 ~ 02:00（60 分钟）'),
    ).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /添加窗口/ }))
    expect(screen.getAllByLabelText('窗口名称')).toHaveLength(4)
    expect(screen.getByDisplayValue('批处理窗口 4')).toBeInTheDocument()

    fireEvent.click(screen.getAllByLabelText('删除窗口')[3])
    fireEvent.click(screen.getAllByLabelText('删除窗口')[2])
    expect(screen.getAllByLabelText('窗口名称')).toHaveLength(2)
    fireEvent.click(screen.getAllByLabelText('删除窗口')[1])
    expect(screen.getAllByLabelText('窗口名称')).toHaveLength(1)
    expect(screen.getByLabelText('删除窗口')).toBeDisabled()
    expect(screen.getByText('无冲突')).toBeInTheDocument()
  })
})
