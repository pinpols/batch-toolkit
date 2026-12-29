import { useCallback, useLayoutEffect, useRef, useState } from 'react'

export function buildFileScopeKey(filePath: string, fileVersion = 0): string {
  return `${fileVersion}:${filePath}`
}

/**
 * 作用域版本号守卫：
 * 只要 scopeKey（如 `fileVersion:filePath`、对账参数签名、重命名目录+规则签名）发生变化，
 * 就严格单调递增 scopeVersion 并同步更新 versionRef，防止 A -> B -> A 往返或同路径重开时
 * 旧报告复活、旧导出继续落盘或迟到异步响应覆盖当前上下文。
 */
export function useScopedVersion(scopeKey: string) {
  const [scope, setScope] = useState(() => ({ key: scopeKey, version: 1 }))
  const scopeVersion = scope.key === scopeKey ? scope.version : scope.version + 1
  if (scope.key !== scopeKey) {
    setScope({ key: scopeKey, version: scope.version + 1 })
  }

  const versionRef = useRef(scopeVersion)
  useLayoutEffect(() => {
    versionRef.current = scopeVersion
  }, [scopeVersion])

  const captureVersion = useCallback(() => versionRef.current, [])
  const isVersionCurrent = useCallback((captured: number) => versionRef.current === captured, [])

  return {
    scopeVersion,
    captureVersion,
    isVersionCurrent,
  }
}
