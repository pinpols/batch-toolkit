import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import ExplorePanel from './ExplorePanel.vue'

const previewLinesMock = vi.fn()
const previewTailMock = vi.fn()

vi.mock('@/lib/ipc', () => ({
  previewLines: (...args: unknown[]) => previewLinesMock(...args),
  previewTail: (...args: unknown[]) => previewTailMock(...args),
  pickSavePath: vi.fn(),
  searchFile: vi.fn(),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

describe('ExplorePanel', () => {
  it('separates header row from tbody while preserving physical line numbers', async () => {
    previewLinesMock.mockResolvedValueOnce({
      startLine: 1,
      lines: ['id,city', '1,北京', '2,上海'],
      hasMore: false,
    })

    const wrapper = mount(ExplorePanel, {
      props: {
        filePath: '/tmp/cities.csv',
        delimiter: ',',
        highlightLine: null,
        busy: false,
      },
    })
    await flushPromises()

    // 切换到表格视图（默认 tableFirstRowHeader = true）
    const tableBtn = wrapper.findAll('button').find((b) => b.text().includes('表格'))
    expect(tableBtn).toBeDefined()
    await tableBtn!.trigger('click')

    const headerTexts = wrapper.findAll('thead th').map((th) => th.text())
    expect(headerTexts.some((t) => t.includes('id'))).toBe(true)
    expect(headerTexts.some((t) => t.includes('city'))).toBe(true)

    // tbody 不得重复渲染首行，且保留真实物理行号 2 与 3
    const bodyRows = wrapper.findAll('tbody tr')
    expect(bodyRows).toHaveLength(2)
    expect(bodyRows[0].findAll('td')[0].text()).toBe('2')
    expect(bodyRows[0].findAll('td')[2].text()).toBe('北京')
    expect(bodyRows[1].findAll('td')[0].text()).toBe('3')
    expect(bodyRows[1].findAll('td')[2].text()).toBe('上海')
  })

  it('ignores stale async preview response when switching files rapidly', async () => {
    let resolveSlow!: (v: unknown) => void
    const slowPromise = new Promise((r) => {
      resolveSlow = r
    })
    previewLinesMock.mockReturnValueOnce(slowPromise).mockResolvedValueOnce({
      startLine: 1,
      lines: ['NEW_FILE_LINE'],
      hasMore: false,
    })

    const wrapper = mount(ExplorePanel, {
      props: {
        filePath: '/tmp/old.csv',
        delimiter: ',',
        highlightLine: null,
        busy: false,
      },
    })

    // 立即切换到新文件
    await wrapper.setProps({ filePath: '/tmp/new.csv' })
    await flushPromises()
    expect(wrapper.text()).toContain('NEW_FILE_LINE')

    // 旧文件的慢请求此时才返回，绝不能覆盖新文件展示
    resolveSlow({
      startLine: 1,
      lines: ['STALE_OLD_LINE'],
      hasMore: false,
    })
    await flushPromises()

    expect(wrapper.text()).toContain('NEW_FILE_LINE')
    expect(wrapper.text()).not.toContain('STALE_OLD_LINE')
  })
})
