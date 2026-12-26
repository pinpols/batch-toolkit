import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import path from 'node:path'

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

function checkFrontendStandards() {
  const files = walkFiles(path.join(ROOT, 'src'), ['.vue', '.ts'])
  const hexColorRe = /#[0-9a-fA-F]{3,8}\b/
  const unsafeDomRe = /\b(innerHTML|outerHTML|insertAdjacentHTML|document\.write)\b/

  for (const file of files) {
    if (file.endsWith('.test.ts')) continue
    const content = readFileSync(file, 'utf8')
    const lines = content.split('\n')

    if (lines.length > 600) {
      violations.push(
        `[fe:size] ${rel(file)} 共 ${lines.length} 行，超过单文件 600 行上限，请拆分组件或 composable`,
      )
    }

    lines.forEach((line, idx) => {
      const lineNo = idx + 1
      if (line.includes('standards-allow')) return

      if (hexColorRe.test(line)) {
        violations.push(
          `[fe:tokens] ${rel(file)}:${lineNo} 禁止硬编码十六进制色值，请使用 src/style.css 语义 CSS 变量`,
        )
      }

      if (unsafeDomRe.test(line)) {
        violations.push(`[fe:security] ${rel(file)}:${lineNo} 禁止使用不安全的原生 HTML 注入 API`)
      }

      if (
        /\boutline-none\b/.test(line) &&
        !line.includes('focus-visible:ring') &&
        !line.includes('focus:ring') &&
        !line.includes('focus:border-')
      ) {
        violations.push(
          `[fe:a11y] ${rel(file)}:${lineNo} 使用 outline-none 时必须提供可见焦点替代样式（如 focus-visible:ring-2）`,
        )
      }
    })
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

  // 禁止业务模块绕过 AtomicOutputFile / path_guard 直接裸写文件，或绕过 bounded_read 无界 read_until
  const rawWriteAllowedFiles = new Set([
    'crates/core/src/atomic.rs',
    'crates/core/src/reconcile/partition.rs', // 仅内部临时分桶文件
  ])
  const rawReadUntilAllowedFiles = new Set([
    'crates/core/src/bounded_read.rs',
    'crates/core/src/sample.rs', // 小窗口预览
  ])

  for (const file of files) {
    const relPath = rel(file).replaceAll('\\', '/')
    const content = readFileSync(file, 'utf8')
    const lines = content.split('\n')
    for (let idx = 0; idx < lines.length; idx += 1) {
      const line = lines[idx]
      // 仅检查生产代码区域，遇到 #[cfg(test)] 后停止
      if (line.trim().startsWith('#[cfg(test)]')) {
        break
      }
      if (line.trim().startsWith('//') || line.includes('standards-allow')) {
        continue
      }
      for (const { re, label } of forbiddenProdPatterns) {
        if (re.test(line)) {
          violations.push(
            `[rust:safety] ${relPath}:${idx + 1} 生产代码禁止使用 ${label}，请改用结构化 Result 错误返回`,
          )
        }
      }
      if (!rawWriteAllowedFiles.has(relPath) && /\b(File::create|fs::write)\s*\(/.test(line)) {
        violations.push(
          `[rust:io-safety] ${relPath}:${idx + 1} 业务模块禁止直接调用 File::create / fs::write，请改用 ensure_distinct_io_paths + AtomicOutputFile`,
        )
      }
      if (!rawReadUntilAllowedFiles.has(relPath) && /\.read_until\s*\(/.test(line)) {
        violations.push(
          `[rust:bounded-read] ${relPath}:${idx + 1} 业务流式扫描禁止直接调用无界 .read_until()，请改用 crate::bounded_read::read_line_bounded`,
        )
      }
    }
  }
}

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
