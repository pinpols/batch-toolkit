import { useSyncExternalStore } from 'react'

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

interface RightDrawerState {
  open: boolean
  width: number
  expanded: boolean
  resizing: boolean
  customDetail: RightDrawerDetail | null
}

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

let state: RightDrawerState = {
  open: false,
  width: loadDrawerWidth(),
  expanded: false,
  resizing: false,
  customDetail: null,
}
const listeners = new Set<() => void>()

function setState(patch: Partial<RightDrawerState>) {
  state = { ...state, ...patch }
  for (const listener of listeners) listener()
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

function getSnapshot(): RightDrawerState {
  return state
}

export function openDrawer() {
  setState({ open: true })
}

export function closeDrawer() {
  setState({ open: false, expanded: false })
}

export function toggleDrawer() {
  if (state.open) {
    setState({ open: false, expanded: false })
  } else {
    setState({ open: true })
  }
}

export function toggleDrawerExpanded() {
  setState({ expanded: !state.expanded })
}

export function setDrawerExpanded(expanded: boolean) {
  if (state.expanded === expanded) return
  setState({ expanded })
}

export function setResizingRightDrawer(resizing: boolean) {
  if (state.resizing === resizing) return
  setState({ resizing })
}

export function setDrawerWidth(nextWidth: number, maxAllowed?: number) {
  const upper =
    maxAllowed !== undefined ? Math.max(MIN_DRAWER_WIDTH, Math.floor(maxAllowed)) : Infinity
  const clamped = Math.min(upper, Math.max(MIN_DRAWER_WIDTH, Math.round(nextWidth)))
  try {
    window.localStorage.setItem(DRAWER_WIDTH_KEY, String(clamped))
  } catch {
    // 忽略受限环境存储异常
  }
  setState({ width: clamped })
}

export function clampDrawerWidth(maxAllowed: number) {
  const upper = Math.max(MIN_DRAWER_WIDTH, Math.floor(maxAllowed))
  if (state.width > upper) {
    setState({ width: upper })
  }
}

export function resetDrawerWidth(maxAllowed?: number) {
  setState({ expanded: false })
  setDrawerWidth(DEFAULT_DRAWER_WIDTH, maxAllowed)
}

export function inspectDetail(detail: RightDrawerDetail) {
  setState({ customDetail: detail, open: true })
}

export function clearDetail() {
  if (state.customDetail === null) return
  setState({ customDetail: null })
}

/** 仅供测试重置模块级状态，业务代码不应直接调用。 */
export function resetRightDrawerStateForTest() {
  state = {
    open: false,
    width: DEFAULT_DRAWER_WIDTH,
    expanded: false,
    resizing: false,
    customDetail: null,
  }
  for (const listener of listeners) listener()
}

export function getRightDrawerState(): RightDrawerState {
  return state
}

/**
 * 公共右侧活动/详情抽屉 API：任意业务面板可直接调用 `inspectDetail(...)`
 * 将选中行、对账差异、异常堆栈或 Hex 摘要推送至右侧栏展示，无需层层透传 props。
 */
export function useRightDrawer() {
  const snapshot = useSyncExternalStore(subscribe, getSnapshot, getSnapshot)

  const rightDrawerShellClass = (() => {
    if (snapshot.open && snapshot.expanded) {
      return 'absolute inset-0 z-20 w-full opacity-100'
    }
    const motion = snapshot.resizing
      ? 'transition-none'
      : 'transition-[width,opacity] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)]'
    return `shrink-0 ${motion} ${snapshot.open ? 'opacity-100' : 'pointer-events-none opacity-0'}`
  })()

  const rightDrawerShellStyle =
    snapshot.open && snapshot.expanded
      ? undefined
      : ({ width: snapshot.open ? `${snapshot.width}px` : '0px' } as const)

  return {
    rightDrawerOpen: snapshot.open,
    rightDrawerWidth: snapshot.width,
    rightDrawerExpanded: snapshot.expanded,
    isResizingRightDrawer: snapshot.resizing,
    rightDrawerShellClass,
    rightDrawerShellStyle,
    customDetail: snapshot.customDetail,
    openDrawer,
    closeDrawer,
    toggleDrawer,
    toggleDrawerExpanded,
    setDrawerExpanded,
    setResizingRightDrawer,
    setDrawerWidth,
    clampDrawerWidth,
    resetDrawerWidth,
    inspectDetail,
    clearDetail,
  }
}
