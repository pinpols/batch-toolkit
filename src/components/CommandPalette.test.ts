import { mount } from '@vue/test-utils'
import { defineComponent, ref } from 'vue'
import { describe, expect, it, vi } from 'vitest'

import CommandPalette from '@/components/CommandPalette.vue'
import { useWorkbenchShortcuts } from '@/composables/useWorkbenchShortcuts'

vi.mock('@/lib/ipcOps', () => ({
  checkAppUpdate: vi.fn(),
}))

const EscapeLayerHost = defineComponent({
  components: { CommandPalette },
  props: {
    onEscapeSpy: {
      type: Function,
      default: undefined,
    },
  },
  setup(props) {
    const paletteOpen = ref(true)
    const settingsOpen = ref(true)
    const platformOpen = ref(true)
    const noticeVisible = ref(true)

    useWorkbenchShortcuts({
      onEscape: () => {
        props.onEscapeSpy?.()
        if (paletteOpen.value) {
          paletteOpen.value = false
          return
        }
        if (settingsOpen.value) {
          settingsOpen.value = false
          return
        }
        if (platformOpen.value) {
          platformOpen.value = false
          return
        }
        if (noticeVisible.value) {
          noticeVisible.value = false
        }
      },
      onTogglePalette: () => {},
      onPickFile: () => {},
      onToggleSettings: () => {},
      onToggleSidebar: () => {},
      onToggleRightDrawer: () => {},
      onToggleTheme: () => {},
      onSelectModule: () => {},
    })

    return { paletteOpen, settingsOpen, platformOpen, noticeVisible }
  },
  template: `
    <div>
      <CommandPalette
        :open="paletteOpen"
        :is-dark="false"
        :recent-files="[]"
        @close="paletteOpen = false"
      />
    </div>
  `,
})

describe('CommandPalette Escape layering', () => {
  it('closes only CommandPalette on Escape without also closing underlying settings/platform/notice', async () => {
    const wrapper = mount(EscapeLayerHost, { attachTo: document.body })
    const input = wrapper.find('input')
    expect(input.exists()).toBe(true)

    // 在 CommandPalette 输入框内按 Escape：必须只关闭 CommandPalette，底层设置/平台弹窗/通知全部保留
    input.element.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
    )
    await wrapper.vm.$nextTick()

    expect(wrapper.vm.paletteOpen).toBe(false)
    expect(wrapper.vm.settingsOpen).toBe(true)
    expect(wrapper.vm.platformOpen).toBe(true)
    expect(wrapper.vm.noticeVisible).toBe(true)

    // 再按一次 Escape：此时才关闭下一层弹窗（settings）
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await wrapper.vm.$nextTick()

    expect(wrapper.vm.settingsOpen).toBe(false)
    expect(wrapper.vm.platformOpen).toBe(true)
    expect(wrapper.vm.noticeVisible).toBe(true)

    wrapper.unmount()
  })

  it('closes only CommandPalette when Escape fires directly on window while palette is open', async () => {
    const onEscape = vi.fn()
    const wrapper = mount(EscapeLayerHost, {
      attachTo: document.body,
      props: { onEscapeSpy: onEscape },
    })

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await wrapper.vm.$nextTick()

    expect(onEscape).toHaveBeenCalledTimes(1)
    expect(wrapper.vm.paletteOpen).toBe(false)
    expect(wrapper.vm.settingsOpen).toBe(true)
    expect(wrapper.vm.platformOpen).toBe(true)
    expect(wrapper.vm.noticeVisible).toBe(true)

    wrapper.unmount()
  })
})
