import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

import { checkIpcBoundaryAst } from './ipc-boundary-check.mjs'

const ROOT = process.cwd()
const violations = []

function walkFiles(dir, extensions) {
  const results = []
  if (!existsSync(dir)) return results
  for (const entry of readdirSync(dir)) {
    const full = path.join(dir, entry)
    const stat = statSync(full)
    if (stat.isDirectory()) {
      results.push(...walkFiles(full, extensions))
    } else if (extensions.some((ext) => entry.endsWith(ext))) {
      results.push(full)
    }
  }
  return results
}

function rel(filePath) {
  return path.relative(ROOT, filePath)
}

function checkRequiredDocs() {
  const required = [
    'AGENTS.md',
    'docs/PRD.md',
    'docs/ROADMAP.md',
    'docs/RUST_STANDARDS.md',
    'docs/UI_DESIGN_STANDARDS.md',
    'docs/ENGINEERING.md',
  ]
  for (const doc of required) {
    const full = path.join(ROOT, doc)
    if (!existsSync(full) || statSync(full).size === 0) {
      violations.push(`[docs] 缺少或为空的权威规范文档：${doc}`)
    }
  }
}

export function checkFrontendSourceLines(relPath, content) {
  const fileViolations = []
  const lines = content.split('\n')
  const hexColorRe = /#[0-9a-fA-F]{3,8}\b/
  const unsafeDomRe =
    /\b(innerHTML|outerHTML|insertAdjacentHTML|document\.write|dangerouslySetInnerHTML)\b/
  const isVue = relPath.endsWith('.vue')
  const isTsx = relPath.endsWith('.tsx') || relPath.endsWith('.jsx')

  if (lines.length > 600) {
    fileViolations.push(
      `[fe:size] ${relPath} 共 ${lines.length} 行，超过单文件 600 行上限，请拆分组件或 composable`,
    )
  }

  lines.forEach((line, idx) => {
    const lineNo = idx + 1

    // 安全红线不可使用 standards-allow 豁免
    if (unsafeDomRe.test(line) || (isVue && /\bv-html\b/.test(line))) {
      fileViolations.push(
        `[fe:security] ${relPath}:${lineNo} 禁止使用不安全的原生 HTML 注入 API（不可豁免）`,
      )
    }

    if (line.includes('standards-allow')) return

    if (hexColorRe.test(line)) {
      fileViolations.push(
        `[fe:tokens] ${relPath}:${lineNo} 禁止硬编码十六进制色值，请使用 src/style.css 语义 CSS 变量`,
      )
    }

    if (
      /\boutline-none\b/.test(line) &&
      !line.includes('focus-visible:ring') &&
      !line.includes('focus:ring') &&
      !line.includes('focus:border-')
    ) {
      fileViolations.push(
        `[fe:a11y] ${relPath}:${lineNo} 使用 outline-none 时必须提供可见焦点替代样式（如 focus-visible:ring-2）`,
      )
    }

    // React 迁移产物（.tsx/.jsx）额外守住字号下限与循环动效降级两条 UI 红线
    if (isTsx) {
      for (const match of line.matchAll(/text-\[(\d+(?:\.\d+)?)px\]/g)) {
        if (Number(match[1]) < 11) {
          fileViolations.push(
            `[fe:a11y] ${relPath}:${lineNo} 字号 ${match[0]} 小于 11px 下限，请使用 >= 11px 的字号`,
          )
        }
      }
      if (
        /\banimate-(?:spin|pulse|bounce|ping)\b/.test(line) &&
        !line.includes('motion-reduce:') &&
        !line.includes('motion-safe:')
      ) {
        fileViolations.push(
          `[fe:a11y] ${relPath}:${lineNo} 循环动效必须配合 motion-reduce 或 motion-safe 前缀尊重减弱动态效果设置`,
        )
      }
    }
  })

  return fileViolations
}

function checkFrontendStandards() {
  const files = walkFiles(path.join(ROOT, 'src'), [
    '.vue',
    '.ts',
    '.tsx',
    '.js',
    '.jsx',
    '.mjs',
    '.mts',
  ])

  for (const file of files) {
    if (
      file.endsWith('.test.ts') ||
      file.endsWith('.test.tsx') ||
      file.endsWith('.test.js') ||
      file.endsWith('.test.mjs')
    ) {
      continue
    }
    const content = readFileSync(file, 'utf8')
    const relPath = rel(file).replaceAll('\\', '/')

    violations.push(...checkIpcBoundaryAst(relPath, content))
    violations.push(...checkFrontendSourceLines(relPath, content))
  }
}

function checkRustCoreStandards() {
  const files = walkFiles(path.join(ROOT, 'crates/core/src'), ['.rs'])
  const forbiddenProdPatterns = [
    { re: /\.unwrap\s*\(/, label: '.unwrap()' },
    { re: /\.expect\s*\(/, label: '.expect()' },
    { re: /\bpanic!\s*\(/, label: 'panic!()' },
    { re: /\bdbg!\s*\(/, label: 'dbg!()' },
    { re: /\btodo!\s*\(/, label: 'todo!()' },
    { re: /\bunimplemented!\s*\(/, label: 'unimplemented!()' },
  ]

  // 禁止业务模块绕过 AtomicOutputFile / OutputTransaction / path_guard 直接裸写文件，
  // 或绕过 bounded_read 无界 read_until / read_line
  const rawWriteAllowedFiles = new Set([
    'crates/core/src/atomic.rs',
    'crates/core/src/reconcile/partition.rs', // 仅内部临时分桶文件
  ])
  const rawReadUntilAllowedFiles = new Set(['crates/core/src/bounded_read.rs'])

  for (const file of files) {
    const relPath = rel(file).replaceAll('\\', '/')
    const content = readFileSync(file, 'utf8')
    const lines = content.split('\n')
    // 精确追踪 #[cfg(test)] 块花括号层级，防止文件末尾测试块之后若出现生产代码被跳过
    let pendingTestBlock = false
    let testBraceDepth = 0

    for (let idx = 0; idx < lines.length; idx += 1) {
      const line = lines[idx]
      const trimmed = line.trim()

      if (testBraceDepth > 0 || pendingTestBlock) {
        const opens = (line.match(/\{/g) ?? []).length
        const closes = (line.match(/\}/g) ?? []).length
        if (pendingTestBlock && opens > 0) {
          pendingTestBlock = false
          testBraceDepth = opens - closes
        } else if (testBraceDepth > 0) {
          testBraceDepth = Math.max(0, testBraceDepth + opens - closes)
        }
        continue
      }
      if (trimmed.startsWith('#[cfg(test)]')) {
        pendingTestBlock = true
        continue
      }
      if (trimmed.startsWith('//') || line.includes('standards-allow')) {
        continue
      }
      for (const { re, label } of forbiddenProdPatterns) {
        if (re.test(line)) {
          violations.push(
            `[rust:safety] ${relPath}:${idx + 1} 生产代码禁止使用 ${label}，请改用结构化 Result 错误返回`,
          )
        }
      }
      if (
        !rawWriteAllowedFiles.has(relPath) &&
        /\b(File::create|fs::write|OpenOptions::new)\s*\(/.test(line)
      ) {
        violations.push(
          `[rust:io-safety] ${relPath}:${idx + 1} 业务模块禁止直接调用 File::create / fs::write / OpenOptions::new，请改用 ensure_distinct_io_paths + AtomicOutputFile / OutputTransaction`,
        )
      }
      if (!rawReadUntilAllowedFiles.has(relPath) && /\.(read_until|read_line)\s*\(/.test(line)) {
        violations.push(
          `[rust:bounded-read] ${relPath}:${idx + 1} 业务流式读取禁止直接调用无界 .read_until() / .read_line()，请改用 crate::bounded_read::read_line_bounded / skip_line_bounded`,
        )
      }
    }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  checkRequiredDocs()
  checkFrontendStandards()
  checkRustCoreStandards()

  if (violations.length > 0) {
    console.error(`\n发现 ${violations.length} 项工程规范红线违约：\n`)
    for (const v of violations) {
      console.error(`  - ${v}`)
    }
    console.error('')
    process.exit(1)
  }

  console.log('[check:standards] 所有文档、前端设计令牌/安全与 Rust 生产安全红线检查通过。')
}
