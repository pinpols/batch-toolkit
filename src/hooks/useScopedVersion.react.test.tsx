import { StrictMode } from 'react'
import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { buildFileScopeKey, useScopedVersion } from '@/hooks/useScopedVersion'

interface ProbeApi {
  capture: () => number
  isCurrent: (version: number) => boolean
}

function ScopeProbe({ scopeKey, onReady }: { scopeKey: string; onReady: (api: ProbeApi) => void }) {
  const { scopeVersion, captureVersion, isVersionCurrent } = useScopedVersion(scopeKey)
  onReady({ capture: captureVersion, isCurrent: isVersionCurrent })
  return <div data-testid="scope-version">{scopeVersion}</div>
}

describe('useScopedVersion', () => {
  it('stays stable under StrictMode mount and strictly increments across A -> B -> A and fileVersion bumps', () => {
    let api!: ProbeApi
    const { rerender } = render(
      <StrictMode>
        <ScopeProbe
          scopeKey={buildFileScopeKey('/tmp/a.csv', 1)}
          onReady={(next) => {
            api = next
          }}
        />
      </StrictMode>,
    )

    expect(screen.getByTestId('scope-version')).toHaveTextContent('1')
    const versionA1 = api.capture()
    expect(versionA1).toBe(1)
    expect(api.isCurrent(versionA1)).toBe(true)

    // A -> B -> A 往返：即便路径恢复为 /tmp/a.csv，版本号也已递增，旧版本必然失效
    rerender(
      <StrictMode>
        <ScopeProbe
          scopeKey={buildFileScopeKey('/tmp/b.csv', 2)}
          onReady={(next) => {
            api = next
          }}
        />
      </StrictMode>,
    )
    expect(screen.getByTestId('scope-version')).toHaveTextContent('2')
    expect(api.isCurrent(versionA1)).toBe(false)

    rerender(
      <StrictMode>
        <ScopeProbe
          scopeKey={buildFileScopeKey('/tmp/a.csv', 1)}
          onReady={(next) => {
            api = next
          }}
        />
      </StrictMode>,
    )
    expect(screen.getByTestId('scope-version')).toHaveTextContent('3')
    expect(api.isCurrent(versionA1)).toBe(false)
    expect(api.isCurrent(3)).toBe(true)

    // 同路径重开（仅 fileVersion 递增）也会推进作用域版本
    rerender(
      <StrictMode>
        <ScopeProbe
          scopeKey={buildFileScopeKey('/tmp/a.csv', 2)}
          onReady={(next) => {
            api = next
          }}
        />
      </StrictMode>,
    )
    expect(screen.getByTestId('scope-version')).toHaveTextContent('4')
    expect(api.isCurrent(3)).toBe(false)
    expect(api.isCurrent(4)).toBe(true)
  })
})
