import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { describe, expect, it } from 'vitest'

import { checkIpcBoundaryAst } from '../../scripts/ipc-boundary-check.mjs'
import * as ipc from '@/lib/ipc'

const SCRIPT_PATH = path.resolve(process.cwd(), 'scripts/check-standards.mjs')

function runStandardsInFixture(files: Record<string, string>): { ok: boolean; output: string } {
  const tmpDir = mkdtempSync(path.join(os.tmpdir(), 'ottok-standards-test-'))
  try {
    const requiredDocs = [
      'AGENTS.md',
      'docs/PRD.md',
      'docs/ROADMAP.md',
      'docs/RUST_STANDARDS.md',
      'docs/UI_DESIGN_STANDARDS.md',
      'docs/ENGINEERING.md',
    ]
    for (const doc of requiredDocs) {
      const full = path.join(tmpDir, doc)
      mkdirSync(path.dirname(full), { recursive: true })
      writeFileSync(full, '# fixture\n', 'utf8')
    }
    for (const [relPath, content] of Object.entries(files)) {
      const full = path.join(tmpDir, relPath)
      mkdirSync(path.dirname(full), { recursive: true })
      writeFileSync(full, content, 'utf8')
    }
    try {
      const stdout = execFileSync(process.execPath, [SCRIPT_PATH], {
        cwd: tmpDir,
        encoding: 'utf8',
        stdio: 'pipe',
      })
      return { ok: true, output: stdout }
    } catch (err: unknown) {
      const e = err as { stdout?: string; stderr?: string }
      return { ok: false, output: `${e.stdout ?? ''}${e.stderr ?? ''}` }
    }
  } finally {
    rmSync(tmpDir, { recursive: true, force: true })
  }
}

describe('IPC boundary tightening', () => {
  it('does not publicly export invoke or Channel from src/lib/ipc.ts', () => {
    expect('invoke' in ipc).toBe(false)
    expect('Channel' in ipc).toBe(false)
  })

  it('rejects all direct, dynamic, global, and indirect-alias IPC bypasses via TypeScript AST analysis', () => {
    // 1. 合法的语义化 IPC 封装应通过
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { invoke } from '@tauri-apps/api/core'\nexport const ping = () => invoke('cmd_ping')\n",
      ),
    ).toEqual([])
    expect(
      checkIpcBoundaryAst(
        'src/components/Demo.vue',
        '<script setup lang="ts">\nimport { ping } from \'@/lib/ipc\'\nvoid ping()\n</script>\n',
      ),
    ).toEqual([])

    // 2. 业务组件直接 import @tauri-apps/api/core（含 standards-allow 注释也不能绕过）
    expect(
      checkIpcBoundaryAst(
        'src/components/Bad.vue',
        "<script setup lang=\"ts\">\nimport { invoke } from '@tauri-apps/api/core' // standards-allow\nvoid invoke('x')\n</script>\n",
      ).length,
    ).toBeGreaterThan(0)

    // 3. 动态 import 与字符串拼接绕过
    expect(
      checkIpcBoundaryAst(
        'src/composables/bad.ts',
        "export const openDialog = () => import('@tauri-apps/plugin-dialog')\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/composables/stealth.ts',
        "const p = '@tauri-apps/' + 'api/core'\nexport const load = () => import(p)\n",
      ).length,
    ).toBeGreaterThan(0)

    // 4. 访问 __TAURI__ / __TAURI_INTERNALS__（直接与计算键拼接）
    expect(
      checkIpcBoundaryAst(
        'src/composables/badGlobal.ts',
        'export const raw = () => (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__\n',
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/composables/stealthGlobal.ts',
        "const key = '__TAU' + 'RI_INTERNALS__'\nexport const peek = () => (window as unknown as Record<string, unknown>)[key]\n",
      ).length,
    ).toBeGreaterThan(0)

    // 5. 业务模块从 @/lib/ipc 导入底层 invoke / Channel
    expect(
      checkIpcBoundaryAst(
        'src/components/Raw.vue',
        "<script setup lang=\"ts\">\nimport { invoke } from '@/lib/ipc'\nvoid invoke('x')\n</script>\n",
      ).length,
    ).toBeGreaterThan(0)

    // 6. 桥接层直接导出、多级间接别名、解构/namespace 别名、default export、泛型透传包装全部拦截
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { Channel, invoke } from '@tauri-apps/api/core'\nexport { Channel, invoke }\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { invoke } from '@tauri-apps/api/core'\nconst a = invoke\nconst b = a\nexport { b }\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import * as core from '@tauri-apps/api/core'\nconst box = { fn: core.invoke }\nexport const { fn: leaked } = box\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { invoke } from '@tauri-apps/api/core'\nconst a = invoke\nexport default { a }\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { invoke } from '@tauri-apps/api/core'\nexport const runAny = (cmd: string, args: Record<string, unknown>) => invoke(cmd, args)\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { invoke } from '@tauri-apps/api/core'\nconst getRaw = () => invoke\nconst leaked = getRaw()\nexport { leaked }\n",
      ).length,
    ).toBeGreaterThan(0)

    // 7. 复核补充的 6 类高阶穿透反例（bind / Object.assign / IIFE / extends Channel / 桥接层 __TAURI* / 模板计算键）
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { invoke } from '@tauri-apps/api/core'\nexport const raw = invoke.bind(null)\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { invoke } from '@tauri-apps/api/core'\nconst box = Object.assign({}, { invoke })\nexport { box }\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { invoke } from '@tauri-apps/api/core'\nexport const leaked = (() => invoke)()\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { Channel } from '@tauri-apps/api/core'\nexport class RawChannel extends Channel {}\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        'export const x = (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__\n',
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/composables/templateBypass.ts',
        "const part = 'INTERNALS'\nexport const peek = () => (window as unknown as Record<string, unknown>)[`__TAURI_${part}__`]\n",
      ).length,
    ).toBeGreaterThan(0)
    expect(
      checkIpcBoundaryAst(
        'src/lib/ipc.ts',
        "import { getCurrentWebview } from '@tauri-apps/api/webview'\nexport const leakWebview = () => getCurrentWebview()\n",
      ).length,
    ).toBeGreaterThan(0)
  })

  it('enforces AST IPC boundary end-to-end including .mjs files when executing scripts/check-standards.mjs', () => {
    const clean = runStandardsInFixture({
      'src/lib/ipc.ts':
        "import { invoke } from '@tauri-apps/api/core'\nexport const ping = () => invoke('cmd_ping')\n",
      'src/components/Demo.vue':
        '<script setup lang="ts">\nimport { ping } from \'@/lib/ipc\'\nvoid ping()\n</script>\n',
    })
    expect(clean.ok).toBe(true)

    const bindLeak = runStandardsInFixture({
      'src/lib/ipc.ts':
        "import { invoke } from '@tauri-apps/api/core'\nexport const raw = invoke.bind(null)\n",
    })
    expect(bindLeak.ok).toBe(false)
    expect(bindLeak.output).toContain('[fe:ipc-boundary]')

    const mjsBypass = runStandardsInFixture({
      'src/lib/sneaky.mjs': "export { invoke } from '@tauri-apps/api/core'\n",
    })
    expect(mjsBypass.ok).toBe(false)
    expect(mjsBypass.output).toContain('[fe:ipc-boundary]')
  })
})
