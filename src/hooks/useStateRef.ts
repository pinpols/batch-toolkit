import { useCallback, useRef, useState } from 'react'

/** 同时返回 state、实时 ref 与同步两者的 setter，避免异步回调读到旧闭包值。 */
export function useStateRef<T>(initialValue: T) {
  const [value, setValue] = useState<T>(initialValue)
  const ref = useRef(value)
  const setSynced = useCallback((next: T) => {
    ref.current = next
    setValue(next)
  }, [])
  return [value, ref, setSynced] as const
}
