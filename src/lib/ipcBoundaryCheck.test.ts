import { describe, expect, it } from 'vitest'

import { checkFrontendSourceLines } from '../../scripts/check-standards.mjs'
import { checkIpcBoundaryAst } from '../../scripts/ipc-boundary-check.mjs'

describe('IPC boundary AST standards gate', () => {
  it('allows typed IPC wrapper functions inside boundary files', () => {
    const code = `
      import { Channel, invoke } from '@tauri-apps/api/core'
      export async function cancelTask(taskId: string) {
        const ch = new Channel<number>()
        return invoke<boolean>('cmd_cancel_task', { taskId, ch })
      }
    `
    expect(checkIpcBoundaryAst('src/lib/ipc.ts', code)).toEqual([])
  })

  it('rejects direct static or dynamic imports of any @tauri-apps/* API in business files including .mjs', () => {
    const directTsx = `
      import { invoke } from '@tauri-apps/api/core'
      export function Bad() { void invoke('x'); return null }
    `
    const otherSubpath = `
      import { getCurrentWindow } from '@tauri-apps/api/window'
      export function Bad() { return getCurrentWindow() }
    `
    const dynamicTsx = `
      export async function bad() {
        const mod = await import('@tauri-apps/plugin-dialog')
        return mod.open()
      }
    `
    const concatDynamic = `
      export async function bad() {
        const m = '@tauri-apps/' + 'api/core'
        return import(m)
      }
    `
    const mjsBypass = `
      export { invoke } from '@tauri-apps/api/core'
    `
    const vueFile = `
      <template><div /></template>
      <script setup lang="ts">
      import { listen } from '@tauri-apps/api/event'
      void listen('evt', () => {})
      </script>
    `
    expect(checkIpcBoundaryAst('src/features/foo/Bad.tsx', directTsx).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/features/foo/Bad.tsx', otherSubpath).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/features/foo/Bad.tsx', dynamicTsx).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/features/foo/Bad.tsx', concatDynamic).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/features/foo/bypass.mjs', mjsBypass).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/components/Bad.vue', vueFile).length).toBeGreaterThan(0)
  })

  it('rejects multi-line, alias, bind, Object.assign, IIFE, wrapper, dynamic invoke and class extends leaks in bridge files', () => {
    const cases: Array<[string, string]> = [
      [
        'multi-line re-export',
        `import { invoke, Channel } from '@tauri-apps/api/core'\nexport {\n  invoke,\n  Channel,\n}`,
      ],
      ['direct from re-export', `export { invoke } from '@tauri-apps/api/core'`],
      ['star re-export', `export * from '@tauri-apps/api/core'`],
      [
        'variable alias',
        `import { invoke as rawInvoke } from '@tauri-apps/api/core'\nconst alias = rawInvoke\nexport { alias as runCommand }`,
      ],
      [
        'export const alias',
        `import { invoke } from '@tauri-apps/api/core'\nexport const leaked = invoke`,
      ],
      [
        'namespace destructuring',
        `import * as core from '@tauri-apps/api/core'\nconst { invoke: fn } = core\nexport { fn }`,
      ],
      [
        'object wrapper default export',
        `import { invoke } from '@tauri-apps/api/core'\nconst bridge = { call: invoke }\nexport default bridge`,
      ],
      [
        'invoke.bind(null)',
        `import { invoke } from '@tauri-apps/api/core'\nexport const raw = invoke.bind(null)`,
      ],
      [
        'Object.assign({}, { invoke })',
        `import { invoke } from '@tauri-apps/api/core'\nconst box = Object.assign({}, { invoke })\nexport { box }`,
      ],
      [
        'IIFE returning invoke',
        `import { invoke } from '@tauri-apps/api/core'\nexport const leaked = (() => invoke)()`,
      ],
      [
        'arrow factory returning invoke',
        `import { invoke } from '@tauri-apps/api/core'\nexport const getRaw = () => invoke`,
      ],
      [
        'dynamic command pass-through wrapper',
        `import { invoke } from '@tauri-apps/api/core'\nexport const runAny = (cmd: string, args?: Record<string, unknown>) => invoke(cmd, args)`,
      ],
      [
        'class extending Channel',
        `import { Channel } from '@tauri-apps/api/core'\nexport class RawChannel extends Channel {}`,
      ],
      [
        'bridge exporting window.__TAURI_INTERNALS__',
        `export const x = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__`,
      ],
      [
        'comma-expression indirect invoke',
        `import { invoke } from '@tauri-apps/api/core'\nexport const f = (c: string) => (0, invoke)(c)`,
      ],
      [
        'ternary indirect invoke',
        `import { invoke } from '@tauri-apps/api/core'\nexport const f = (c: string) => (true ? invoke : (() => {}))(c)`,
      ],
      ['bridge dynamic import leak', `export const steal = () => import('@tauri-apps/api/core')`],
    ]

    for (const [label, snippet] of cases) {
      expect(checkIpcBoundaryAst('src/lib/ipc.ts', snippet).length, label).toBeGreaterThan(0)
    }
  })

  it('rejects direct and template-computed __TAURI* globals in business files and raw leaks in runtime.ts', () => {
    const runtimeCode = `
      export function isTauriRuntime(): boolean {
        const w = window as Window & { __TAURI_INTERNALS__?: unknown; isTauri?: boolean }
        return Boolean(w.__TAURI_INTERNALS__ || w.isTauri)
      }
    `
    const runtimeLeak = `
      export const raw = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__
    `
    const badProp = `export function f() { return (window as unknown as Record<string, unknown>).__TAURI__ }`
    const badIndex = `export function f() { return (window as unknown as Record<string, unknown>)['__TAURI_INTERNALS__'] }`
    const badTemplate = `const part = 'INTERNALS'; export function f() { return (window as unknown as Record<string, unknown>)[\`__TAURI_\${part}__\`] }`
    const badIdent = `export function f() { return typeof __TAURI_IPC__ }`

    expect(checkIpcBoundaryAst('src/lib/runtime.ts', runtimeCode)).toEqual([])
    expect(checkIpcBoundaryAst('src/lib/runtime.ts', runtimeLeak).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/features/a/Bad.tsx', badProp).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/features/a/Bad.tsx', badIndex).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/features/a/Bad.tsx', badTemplate).length).toBeGreaterThan(0)
    expect(checkIpcBoundaryAst('src/features/a/Bad.tsx', badIdent).length).toBeGreaterThan(0)
  })

  it('forbids standards-allow from bypassing dangerouslySetInnerHTML or v-html security checks', () => {
    const tsxBypass = `export const Bad = () => <div dangerouslySetInnerHTML={{ __html: 'x' }} /> // standards-allow`
    const vueBypass = `<template><div v-html="raw" /><!-- standards-allow --></template>`

    expect(checkFrontendSourceLines('src/features/a/Bad.tsx', tsxBypass)).toEqual(
      expect.arrayContaining([expect.stringContaining('[fe:security]')]),
    )
    expect(checkFrontendSourceLines('src/components/Bad.vue', vueBypass)).toEqual(
      expect.arrayContaining([expect.stringContaining('[fe:security]')]),
    )
  })
})
