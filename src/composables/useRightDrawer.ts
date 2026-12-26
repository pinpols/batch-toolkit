import { computed, ref } from 'vue'

export interface RightDrawerDetailField {
  label: string
  value: string
  mono?: boolean
}

export interface RightDrawerDetail {
  title: string
  subtitle?: string
  fields?: RightDrawerDetailField[]
  rawText?: string
}

export const DEFAULT_DRAWER_WIDTH = 300
export const MIN_DRAWER_WIDTH = 240
/** 主工作区拖拽时至少保留的宽度（始终并排分栏，绝不使用浮层遮挡主内容） */
export const MIN_MAIN_PANE_WIDTH = 580
const DRAWER_WIDTH_KEY = 'ottok.rightDrawer.width'

function loadDrawerWidth(): number {
  try {
    const raw = window.localStorage.getItem(DRAWER_WIDTH_KEY)
    const num = raw ? Number(raw) : NaN
    if (Number.isFinite(num) && num >= MIN_DRAWER_WIDTH) {
      return Math.round(num)
    }
  } catch {
    // 忽略受限环境存储异常
  }
  return DEFAULT_DRAWER_WIDTH
}

const rightDrawerOpen = ref(false)
const rightDrawerWidth = ref<number>(loadDrawerWidth())
const rightDrawerExpanded = ref(false)
const isResizingRightDrawer = ref(false)
const customDetail = ref<RightDrawerDetail | null>(null)

/**
 * 公共右侧活动/详情抽屉 API：任意业务面板可直接调用 `inspectDetail(...)`
 * 将选中行、对账差异、异常堆栈或 Hex 摘要推送至右侧栏展示，无需层层透传 props。
 */
export function useRightDrawer() {
  function openDrawer() {
    rightDrawerOpen.value = true
  }

  function closeDrawer() {
    rightDrawerOpen.value = false
    rightDrawerExpanded.value = false
  }

  function toggleDrawer() {
    rightDrawerOpen.value = !rightDrawerOpen.value
    if (!rightDrawerOpen.value) rightDrawerExpanded.value = false
  }

  function toggleDrawerExpanded() {
    rightDrawerExpanded.value = !rightDrawerExpanded.value
  }

  function setDrawerWidth(nextWidth: number, maxAllowed?: number) {
    const upper =
      maxAllowed !== undefined ? Math.max(MIN_DRAWER_WIDTH, Math.floor(maxAllowed)) : Infinity
    const clamped = Math.min(upper, Math.max(MIN_DRAWER_WIDTH, Math.round(nextWidth)))
    rightDrawerWidth.value = clamped
    try {
      window.localStorage.setItem(DRAWER_WIDTH_KEY, String(clamped))
    } catch {
      // 忽略受限环境存储异常
    }
  }

  function clampDrawerWidth(maxAllowed: number) {
    const upper = Math.max(MIN_DRAWER_WIDTH, Math.floor(maxAllowed))
    if (rightDrawerWidth.value > upper) {
      rightDrawerWidth.value = upper
    }
  }

  function resetDrawerWidth(maxAllowed?: number) {
    rightDrawerExpanded.value = false
    setDrawerWidth(DEFAULT_DRAWER_WIDTH, maxAllowed)
  }

  function inspectDetail(detail: RightDrawerDetail) {
    customDetail.value = detail
    rightDrawerOpen.value = true
  }

  function clearDetail() {
    customDetail.value = null
  }

  const rightDrawerShellClass = computed(() => {
    if (rightDrawerOpen.value && rightDrawerExpanded.value) {
      return 'absolute inset-0 z-20 w-full opacity-100'
    }
    const motion = isResizingRightDrawer.value
      ? 'transition-none'
      : 'transition-[width,opacity] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)]'
    return `shrink-0 ${motion} ${rightDrawerOpen.value ? 'opacity-100' : 'pointer-events-none opacity-0'}`
  })

  const rightDrawerShellStyle = computed(() =>
    rightDrawerOpen.value && rightDrawerExpanded.value
      ? undefined
      : { width: rightDrawerOpen.value ? `${rightDrawerWidth.value}px` : '0px' },
  )

  return {
    rightDrawerOpen,
    rightDrawerWidth,
    rightDrawerExpanded,
    isResizingRightDrawer,
    rightDrawerShellClass,
    rightDrawerShellStyle,
    customDetail,
    openDrawer,
    closeDrawer,
    toggleDrawer,
    toggleDrawerExpanded,
    setDrawerWidth,
    clampDrawerWidth,
    resetDrawerWidth,
    inspectDetail,
    clearDetail,
  }
}
