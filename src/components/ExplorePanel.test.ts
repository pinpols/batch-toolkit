import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import ExplorePanel from './ExplorePanel.vue'

const previewLinesMock = vi.fn()
const previewTailMock = vi.fn()
const searchFileMock = vi.fn()

vi.mock('@/lib/ipc', () => ({
  previewLines: (...args: unknown[]) => previewLinesMock(...args),
  previewTail: (...args: unknown[]) => previewTailMock(...args),
  pickSavePath: vi.fn(),
  searchFile: (...args: unknown[]) => searchFileMock(...args),
  createTaskId: (prefix: string) => `${prefix}-test`,
}))

describe('ExplorePanel', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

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

  it('clears preview, search results, and highlight when clearing or switching files and blocks stale search writeback', async () => {
    let resolveSlowSearch!: (v: unknown) => void
    previewLinesMock
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        startLine: 1,
        lines: ['LINE_A_1', 'LINE_A_2'],
        hasMore: false,
      })
      .mockResolvedValueOnce({
        fileName: 'b.csv',
        startLine: 1,
        lines: ['LINE_B_1'],
        hasMore: false,
      })

    searchFileMock.mockReturnValueOnce(
      new Promise((resolve) => {
        resolveSlowSearch = resolve
      }),
    )

    const wrapper = mount(ExplorePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        highlightLine: 2,
        highlightSeq: 1,
        busy: false,
      },
    })
    await flushPromises()
    expect(wrapper.text()).toContain('LINE_A_2')
    expect(wrapper.find('.text-\\[var\\(--destructive\\)\\]').text()).toContain('LINE_A_2')

    // 发起文件 A 的异步搜索
    await wrapper.find('input[placeholder*="订单号"]').setValue('ORDER_A')
    const searchBtn = wrapper.findAll('button').find((b) => b.text().trim() === '搜索')
    await searchBtn!.trigger('click')

    // 搜索尚未返回时切换到文件 B
    await wrapper.setProps({ filePath: '/tmp/b.csv', highlightLine: null })
    await flushPromises()
    expect(wrapper.text()).toContain('LINE_B_1')
    expect(wrapper.text()).not.toContain('LINE_A_2')

    // 旧文件 A 的搜索结果姗姗来迟，绝不能写回文件 B 的搜索面板
    resolveSlowSearch({
      fileName: 'a.csv',
      scannedLines: 10,
      totalMatches: 1,
      elapsedMs: 5,
      exportedPath: null,
      matches: [{ lineNumber: 2, byteOffset: 10, preview: 'STALE_MATCH_FROM_A' }],
    })
    await flushPromises()
    expect(wrapper.text()).not.toContain('STALE_MATCH_FROM_A')

    // 清空文件后，旧预览与高亮必须完全清空
    await wrapper.setProps({ filePath: '' })
    await flushPromises()
    expect(wrapper.text()).not.toContain('LINE_B_1')
  })

  it('supports jumping repeatedly to the exact same line number via highlightSeq', async () => {
    previewLinesMock
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        startLine: 1,
        lines: ['L1', 'L2'],
        hasMore: true,
      })
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        startLine: 37,
        lines: ['L37', 'L38', 'L39', 'L40', 'L41', 'TARGET_42'],
        hasMore: true,
      })
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        startLine: 87,
        lines: ['L87'],
        hasMore: false,
      })
      .mockResolvedValueOnce({
        fileName: 'a.csv',
        startLine: 37,
        lines: ['L37', 'L38', 'L39', 'L40', 'L41', 'TARGET_42'],
        hasMore: true,
      })

    const wrapper = mount(ExplorePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        highlightLine: null,
        highlightSeq: 0,
        busy: false,
      },
    })
    await flushPromises()

    // 第一次跳转到第 42 行
    await wrapper.setProps({ highlightLine: 42, highlightSeq: 1 })
    await flushPromises()
    expect(previewLinesMock).toHaveBeenLastCalledWith('/tmp/a.csv', 37, 50)
    expect(wrapper.text()).toContain('TARGET_42')

    // 用户翻到下一页（高亮被清除）
    const nextBtn = wrapper.findAll('button').find((b) => b.text().includes('下一页'))
    await nextBtn!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('L87')

    // 再次跳转到同一行 42（highlightSeq 递增），必须重新加载并高亮第 42 行
    await wrapper.setProps({ highlightLine: 42, highlightSeq: 2 })
    await flushPromises()
    expect(previewLinesMock).toHaveBeenLastCalledWith('/tmp/a.csv', 37, 50)
    expect(wrapper.text()).toContain('TARGET_42')
    expect(wrapper.find('.text-\\[var\\(--destructive\\)\\]').text()).toContain('TARGET_42')
  })

  it('emits explicit error outcome on taskEnd when search fails after switching files', async () => {
    let rejectSearch!: (err: Error) => void
    previewLinesMock.mockResolvedValue({
      fileName: 'a.csv',
      startLine: 1,
      lines: ['L1'],
      hasMore: false,
    })
    searchFileMock.mockReturnValueOnce(
      new Promise((_resolve, reject) => {
        rejectSearch = reject
      }),
    )

    const wrapper = mount(ExplorePanel, {
      props: {
        filePath: '/tmp/a.csv',
        delimiter: ',',
        highlightLine: null,
        busy: false,
      },
    })
    await flushPromises()

    await wrapper.find('input[placeholder*="订单号"]').setValue('KEY')
    const searchBtn = wrapper.findAll('button').find((b) => b.text().trim() === '搜索')!
    await searchBtn.trigger('click')

    // 搜索期间切文件，旧搜索失败
    await wrapper.setProps({ filePath: '/tmp/b.csv' })
    rejectSearch(new Error('检索中断'))
    await flushPromises()

    expect(wrapper.emitted('notify')).toBeUndefined()
    expect(wrapper.emitted('taskEnd')).toEqual([
      ['search-test', { status: 'error', message: '检索中断' }],
    ])
  })

  it('reloads preview and clears stale search results when fileVersion increments on the same path, and clears search on failed rerun', async () => {
    previewLinesMock
      .mockResolvedValueOnce({
        fileName: 'same.csv',
        startLine: 1,
        lines: ['V1_LINE'],
        hasMore: false,
      })
      .mockResolvedValueOnce({
        fileName: 'same.csv',
        startLine: 1,
        lines: ['V2_LINE'],
        hasMore: false,
      })
    searchFileMock
      .mockResolvedValueOnce({
        fileName: 'same.csv',
        scannedLines: 1,
        totalMatches: 1,
        elapsedMs: 2,
        exportedPath: null,
        matches: [{ lineNumber: 1, byteOffset: 0, preview: 'FIRST_HIT' }],
      })
      .mockRejectedValueOnce(new Error('文件读取失败'))

    const wrapper = mount(ExplorePanel, {
      props: {
        filePath: '/tmp/same.csv',
        fileVersion: 1,
        delimiter: ',',
        highlightLine: null,
        busy: false,
      },
    })
    await flushPromises()
    expect(wrapper.text()).toContain('V1_LINE')

    await wrapper.find('input[placeholder*="订单号"]').setValue('HIT')
    const searchBtn = wrapper.findAll('button').find((b) => b.text().trim() === '搜索')!
    await searchBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('FIRST_HIT')

    // 二次同参数搜索失败：第一次命中结果必须立即清空
    await searchBtn.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('FIRST_HIT')

    // 同路径 fileVersion 递增：必须重新加载新内容
    await wrapper.setProps({ fileVersion: 2 })
    await flushPromises()
    expect(wrapper.text()).toContain('V2_LINE')
    expect(wrapper.text()).not.toContain('V1_LINE')
  })
})
