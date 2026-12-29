/** 判断当前是否运行在 Tauri 原生壳中；浏览器预览与单测环境走模拟 IPC。 */
export function isTauriRuntime(): boolean {
  if (typeof window === 'undefined') return false
  const w = window as Window & { __TAURI_INTERNALS__?: unknown; isTauri?: boolean }
  return Boolean(w.__TAURI_INTERNALS__ || w.isTauri)
}
