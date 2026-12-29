import { parse as parseVueSfc } from '@vue/compiler-sfc'
import ts from 'typescript'

export const IPC_BRIDGE_FILES = new Set([
  'src/lib/ipc.ts',
  'src/lib/ipcOps.ts',
  'src/lib/ipcPlatform.ts',
  'src/lib/ipcFileOps.ts',
])

export const TAURI_RUNTIME_PROBE_FILES = new Set(['src/lib/runtime.ts'])

const FORBIDDEN_RAW_EXPORTS = new Set([
  'invoke',
  'Channel',
  'listen',
  'getCurrentWebview',
  'open',
  'save',
])
const TAURI_GLOBAL_NAMES = new Set(['__TAURI__', '__TAURI_INTERNALS__', '__TAURI_IPC__'])
const SAFE_DIRECT_TAURI_CALLS = new Set(['open', 'save', 'listen', 'getCurrentWebview'])

function isTauriModuleSpecifier(specifier) {
  return specifier === '@tauri-apps' || specifier.startsWith('@tauri-apps/')
}

function isIpcModuleSpecifier(specifier) {
  return (
    specifier === '@/lib/ipc' ||
    specifier === '@/lib/ipcOps' ||
    specifier === '@/lib/ipcPlatform' ||
    specifier === '@/lib/ipcFileOps' ||
    /(?:^|\/)ipc(?:Ops|Platform|FileOps)?(?:\.(?:ts|tsx|mts|js|jsx|mjs|cjs))?$/.test(specifier)
  )
}

function hasExportModifier(node) {
  return Boolean(
    ts.canHaveModifiers(node) &&
    ts.getModifiers(node)?.some((m) => m.kind === ts.SyntaxKind.ExportKeyword),
  )
}

function unwrapExpr(expr) {
  let curr = expr
  while (
    ts.isParenthesizedExpression(curr) ||
    ts.isAsExpression(curr) ||
    ts.isNonNullExpression(curr) ||
    ts.isSatisfiesExpression(curr)
  ) {
    curr = curr.expression
  }
  return curr
}

function collectBindingNames(nameNode, out) {
  if (ts.isIdentifier(nameNode)) {
    out.push(nameNode.text)
    return
  }
  if (ts.isObjectBindingPattern(nameNode) || ts.isArrayBindingPattern(nameNode)) {
    for (const el of nameNode.elements) {
      if (ts.isBindingElement(el)) collectBindingNames(el.name, out)
    }
  }
}

function evaluateStaticString(node, stringConsts) {
  const curr = unwrapExpr(node)
  if (ts.isStringLiteral(curr) || ts.isNoSubstitutionTemplateLiteral(curr)) {
    return curr.text
  }
  if (ts.isIdentifier(curr)) {
    return stringConsts.get(curr.text) ?? null
  }
  if (ts.isTemplateExpression(curr)) {
    let acc = curr.head.text
    for (const span of curr.templateSpans) {
      const val = evaluateStaticString(span.expression, stringConsts)
      if (val === null) return null
      acc += val + span.literal.text
    }
    return acc
  }
  if (ts.isBinaryExpression(curr) && curr.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    const left = evaluateStaticString(curr.left, stringConsts)
    const right = evaluateStaticString(curr.right, stringConsts)
    if (left !== null && right !== null) return left + right
  }
  return null
}

function collectStringConsts(sourceFile) {
  const map = new Map()
  let changed = true
  while (changed) {
    changed = false
    const visit = (node) => {
      if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) {
        if (!map.has(node.name.text)) {
          const val = evaluateStaticString(node.initializer, map)
          if (val !== null) {
            map.set(node.name.text, val)
            changed = true
          }
        }
      }
      ts.forEachChild(node, visit)
    }
    visit(sourceFile)
  }
  return map
}

function lineOf(sourceFile, node, lineOffset) {
  return sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile)).line + 1 + lineOffset
}

function extractRootIdentifier(expr) {
  const curr = unwrapExpr(expr)
  if (ts.isIdentifier(curr)) return curr.text
  if (ts.isPropertyAccessExpression(curr) || ts.isElementAccessExpression(curr)) {
    return extractRootIdentifier(curr.expression)
  }
  return null
}

function isSafeStaticInvokeCall(callExpr, invokeNames, stringConsts) {
  const callee = unwrapExpr(callExpr.expression)
  // 禁止对 invoke 做成员方法调用（如 invoke.bind(null) / invoke.call(...) / invoke['bind'](...)）
  if (ts.isPropertyAccessExpression(callee) || ts.isElementAccessExpression(callee)) {
    const baseRoot = extractRootIdentifier(callee.expression)
    if (baseRoot && invokeNames.has(baseRoot)) {
      const propName = ts.isPropertyAccessExpression(callee) ? callee.name.text : null
      if (propName === 'invoke') {
        const firstArg = callExpr.arguments[0]
        return Boolean(firstArg && evaluateStaticString(firstArg, stringConsts) !== null)
      }
      return false
    }
    return true
  }
  const root = extractRootIdentifier(callee)
  if (!root || !invokeNames.has(root)) return true
  const firstArg = callExpr.arguments[0]
  if (!firstArg) return false
  return evaluateStaticString(firstArg, stringConsts) !== null
}

/**
 * 判断一次调用是否为桥接层内合法的 Tauri 运行时调用（返回业务结果而非暴露原语本身）：
 * - 直接调用 `invoke('cmd_...', ...)`（首参必须为静态命令字符串）
 * - 直接调用 `open(...)` / `save(...)` / `listen(...)` / `getCurrentWebview()`
 * - `getCurrentWebview().onDragDropEvent(...)`
 * - `runtime.ts` 中 `Boolean(...)` 运行时探测封装
 */
function isSafeTauriRuntimeCall(callExpr, ctx) {
  const callee = unwrapExpr(callExpr.expression)
  if (ts.isIdentifier(callee)) {
    if (ctx.allowBooleanRuntimeProbe && callee.text === 'Boolean') {
      return true
    }
    if (ctx.invokeNames.has(callee.text)) {
      return isSafeStaticInvokeCall(callExpr, ctx.invokeNames, ctx.stringConsts)
    }
    return ctx.safeCallNames.has(callee.text)
  }
  if (ts.isPropertyAccessExpression(callee) && ts.isCallExpression(callee.expression)) {
    const innerCallee = unwrapExpr(callee.expression.expression)
    if (
      ts.isIdentifier(innerCallee) &&
      ctx.safeCallNames.has(innerCallee.text) &&
      callee.name.text === 'onDragDropEvent'
    ) {
      return true
    }
  }
  return false
}

/**
 * 检查类声明/类表达式是否通过继承或成员暴露受污染原语（如 `export class RawChannel extends Channel {}`）
 */
function classReferencesTainted(classNode, ctx) {
  if (classNode.heritageClauses) {
    for (const clause of classNode.heritageClauses) {
      for (const typeNode of clause.types) {
        if (exprReferencesTainted(typeNode.expression, ctx)) return true
      }
    }
  }
  for (const member of classNode.members) {
    if (ts.isPropertyDeclaration(member) && member.initializer) {
      if (
        exprReferencesTainted(member.initializer, ctx) ||
        isLeakyTauriWrapper(member.initializer, ctx)
      ) {
        return true
      }
    } else if (
      (ts.isMethodDeclaration(member) || ts.isGetAccessorDeclaration(member)) &&
      isLeakyTauriWrapper(member, ctx)
    ) {
      return true
    }
  }
  return false
}

/**
 * 检查表达式是否直接或间接暴露受污染原语值本身：
 * - 不下钻普通函数体（由 isLeakyTauriWrapper 负责函数检查），但会识别并穿透 IIFE `(() => invoke)()`
 * - 拦截 `invoke.bind(null)`、`Object.assign({}, { invoke })`、`new Channel()`、`class extends Channel` 等全部组合绕过
 */
function exprReferencesTainted(node, ctx) {
  let found = false
  const visit = (curr) => {
    if (found) return
    if (ts.isFunctionLike(curr)) return
    if (ts.isClassExpression(curr)) {
      if (classReferencesTainted(curr, ctx)) found = true
      return
    }
    if (ts.isCallExpression(curr)) {
      if (isSafeTauriRuntimeCall(curr, ctx)) return
      const callee = unwrapExpr(curr.expression)
      // 1. IIFE：(() => invoke)() / (function () { return invoke })()
      if (ts.isFunctionLike(callee)) {
        if (isLeakyTauriWrapper(callee, ctx)) {
          found = true
          return
        }
      } else {
        // 2. 方法调用、受污染工厂调用或间接表达式 callee（如 invoke.bind(null) / (0, invoke)(c) / (cond ? invoke : noop)(c)）
        const root = extractRootIdentifier(callee)
        if (
          (root && (ctx.tainted.has(root) || ctx.taintedFactories.has(root))) ||
          exprReferencesTainted(callee, ctx)
        ) {
          found = true
          return
        }
      }
      // 3. 参数中携带受污染原语（如 Object.assign({}, { invoke }) / Object.freeze(invoke)）
      for (const arg of curr.arguments) {
        if (exprReferencesTainted(arg, ctx) || isLeakyTauriWrapper(arg, ctx)) {
          found = true
          return
        }
      }
      return
    }
    if (ts.isIdentifier(curr)) {
      if (ctx.tainted.has(curr.text) || TAURI_GLOBAL_NAMES.has(curr.text)) found = true
      return
    }
    if (ts.isPropertyAccessExpression(curr)) {
      if (TAURI_GLOBAL_NAMES.has(curr.name.text)) {
        found = true
        return
      }
      visit(curr.expression)
      return
    }
    if (ts.isElementAccessExpression(curr)) {
      const prop = curr.argumentExpression
        ? evaluateStaticString(curr.argumentExpression, ctx.stringConsts)
        : null
      if (prop && TAURI_GLOBAL_NAMES.has(prop)) {
        found = true
        return
      }
      visit(curr.expression)
      if (curr.argumentExpression) visit(curr.argumentExpression)
      return
    }
    if (ts.isPropertyAssignment(curr)) {
      visit(curr.initializer)
      return
    }
    if (ts.isShorthandPropertyAssignment(curr)) {
      if (ctx.tainted.has(curr.name.text) || TAURI_GLOBAL_NAMES.has(curr.name.text)) found = true
      return
    }
    if (ts.isTypeNode(curr)) return
    ts.forEachChild(curr, visit)
  }
  visit(node)
  return found
}

/**
 * 判断函数是否变相透传 Tauri 底层原语：
 * - 返回受污染原语、别名、`new Channel()`、`invoke.bind(...)`、`Object.assign({}, { invoke })` 等
 * - 以非静态字符串字面量透传调用 invoke（如 `(cmd, args) => invoke(cmd, args)`）
 */
function isLeakyTauriWrapper(fnNode, ctx) {
  if (!ts.isFunctionLike(fnNode) || !fnNode.body) return false
  let leaky = false
  const checkReturnExpr = (expr) => {
    if (!expr) return
    const unwrapped = ts.isAwaitExpression(expr) ? expr.expression : expr
    if (ts.isCallExpression(unwrapped) && isSafeTauriRuntimeCall(unwrapped, ctx)) {
      return
    }
    if (exprReferencesTainted(unwrapped, ctx) || isLeakyTauriWrapper(unwrapped, ctx)) {
      leaky = true
    }
  }

  if (!ts.isBlock(fnNode.body)) {
    checkReturnExpr(fnNode.body)
  } else {
    const visit = (curr) => {
      if (leaky) return
      if (curr !== fnNode && ts.isFunctionLike(curr)) return
      if (ts.isReturnStatement(curr) && curr.expression) {
        checkReturnExpr(curr.expression)
      }
      if (
        ts.isCallExpression(curr) &&
        !isSafeStaticInvokeCall(curr, ctx.invokeNames, ctx.stringConsts)
      ) {
        leaky = true
      }
      ts.forEachChild(curr, visit)
    }
    visit(fnNode.body)
  }
  return leaky
}

function scriptKindForPath(relPath) {
  if (relPath.endsWith('.tsx')) return ts.ScriptKind.TSX
  if (relPath.endsWith('.jsx')) return ts.ScriptKind.JSX
  if (relPath.endsWith('.js') || relPath.endsWith('.mjs') || relPath.endsWith('.cjs')) {
    return ts.ScriptKind.JS
  }
  return ts.ScriptKind.TS
}

function extractScripts(relPath, content) {
  if (!relPath.endsWith('.vue')) {
    return [{ code: content, lineOffset: 0, kind: scriptKindForPath(relPath) }]
  }
  const { descriptor } = parseVueSfc(content, { filename: relPath })
  const blocks = []
  for (const block of [descriptor.script, descriptor.scriptSetup]) {
    if (!block?.content) continue
    const lang = block.lang || 'js'
    const kind =
      lang === 'tsx'
        ? ts.ScriptKind.TSX
        : lang === 'ts'
          ? ts.ScriptKind.TS
          : lang === 'jsx'
            ? ts.ScriptKind.JSX
            : ts.ScriptKind.JS
    blocks.push({ code: block.content, lineOffset: block.loc.start.line - 1, kind })
  }
  return blocks
}

function checkTauriGlobals(relPath, sourceFile, lineOffset, stringConsts, violations) {
  const visit = (node) => {
    if (ts.isIdentifier(node) && TAURI_GLOBAL_NAMES.has(node.text)) {
      violations.push(
        `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, node, lineOffset)} 禁止直接访问 ${node.text} 绕过 IPC 封装层`,
      )
      return
    }
    if (
      ts.isStringLiteral(node) ||
      ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateExpression(node) ||
      (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.PlusToken)
    ) {
      const val = evaluateStaticString(node, stringConsts)
      if (val && TAURI_GLOBAL_NAMES.has(val)) {
        violations.push(
          `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, node, lineOffset)} 禁止通过字符串或模板键访问 ${val} 绕过 IPC 封装层`,
        )
        return
      }
    }
    ts.forEachChild(node, visit)
  }
  visit(sourceFile)
}

function checkDynamicTauriImports(relPath, sourceFile, lineOffset, stringConsts, violations) {
  const visit = (node) => {
    if (ts.isCallExpression(node)) {
      const isDynamicImport = node.expression.kind === ts.SyntaxKind.ImportKeyword
      const isRequire = ts.isIdentifier(node.expression) && node.expression.text === 'require'
      if ((isDynamicImport || isRequire) && node.arguments[0]) {
        const target = evaluateStaticString(node.arguments[0], stringConsts)
        if (target && isTauriModuleSpecifier(target)) {
          violations.push(
            `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, node, lineOffset)} 禁止通过动态导入绕过 IPC 边界 (${target})`,
          )
        }
      }
    }
    ts.forEachChild(node, visit)
  }
  visit(sourceFile)
}

function checkBridgeSourceFile(
  relPath,
  sourceFile,
  lineOffset,
  violations,
  allowBooleanRuntimeProbe = false,
) {
  const stringConsts = collectStringConsts(sourceFile)
  if (!allowBooleanRuntimeProbe) {
    checkTauriGlobals(relPath, sourceFile, lineOffset, stringConsts, violations)
  }
  checkDynamicTauriImports(relPath, sourceFile, lineOffset, stringConsts, violations)

  const ctx = {
    stringConsts,
    allowBooleanRuntimeProbe,
    tainted: new Set(),
    taintedFactories: new Set(),
    invokeNames: new Set(),
    safeCallNames: new Set(),
  }

  // 1. 标记所有来自 @tauri-apps/* 的原始导入绑定
  for (const stmt of sourceFile.statements) {
    if (ts.isImportDeclaration(stmt) && ts.isStringLiteral(stmt.moduleSpecifier)) {
      const mod = stmt.moduleSpecifier.text
      if (!isTauriModuleSpecifier(mod) || !stmt.importClause) continue
      if (stmt.importClause.name) {
        ctx.tainted.add(stmt.importClause.name.text)
      }
      const bindings = stmt.importClause.namedBindings
      if (bindings) {
        if (ts.isNamespaceImport(bindings)) {
          ctx.tainted.add(bindings.name.text)
          ctx.invokeNames.add(bindings.name.text)
        } else if (ts.isNamedImports(bindings)) {
          for (const el of bindings.elements) {
            const orig = el.propertyName?.text ?? el.name.text
            const local = el.name.text
            ctx.tainted.add(local)
            if (orig === 'invoke') ctx.invokeNames.add(local)
            if (SAFE_DIRECT_TAURI_CALLS.has(orig)) ctx.safeCallNames.add(local)
          }
        }
      }
    }
  }

  // 2. 不动点传播：追踪多级变量别名、解构、bind/Object.assign/IIFE、类继承与透传包装函数
  let changed = true
  while (changed) {
    changed = false
    const visit = (node) => {
      if (ts.isVariableDeclaration(node) && node.initializer) {
        const isFactory = isLeakyTauriWrapper(node.initializer, ctx)
        const rhsTainted = exprReferencesTainted(node.initializer, ctx) || isFactory
        if (rhsTainted) {
          const rhsInvoke = exprReferencesTainted(node.initializer, {
            ...ctx,
            tainted: ctx.invokeNames,
          })
          const names = []
          collectBindingNames(node.name, names)
          for (const n of names) {
            if (!ctx.tainted.has(n)) {
              ctx.tainted.add(n)
              changed = true
            }
            if (isFactory && !ctx.taintedFactories.has(n)) {
              ctx.taintedFactories.add(n)
              changed = true
            }
            if (rhsInvoke && !ctx.invokeNames.has(n)) {
              ctx.invokeNames.add(n)
              changed = true
            }
          }
        }
      } else if (ts.isFunctionDeclaration(node) && node.name) {
        if (isLeakyTauriWrapper(node, ctx)) {
          if (!ctx.tainted.has(node.name.text)) {
            ctx.tainted.add(node.name.text)
            changed = true
          }
          if (!ctx.taintedFactories.has(node.name.text)) {
            ctx.taintedFactories.add(node.name.text)
            changed = true
          }
        }
      } else if (ts.isClassDeclaration(node) && node.name) {
        if (classReferencesTainted(node, ctx) && !ctx.tainted.has(node.name.text)) {
          ctx.tainted.add(node.name.text)
          changed = true
        }
      } else if (
        ts.isBinaryExpression(node) &&
        node.operatorToken.kind === ts.SyntaxKind.EqualsToken
      ) {
        const lhs = extractRootIdentifier(node.left)
        const isFactory = isLeakyTauriWrapper(node.right, ctx)
        if (lhs && (exprReferencesTainted(node.right, ctx) || isFactory)) {
          if (!ctx.tainted.has(lhs)) {
            ctx.tainted.add(lhs)
            changed = true
          }
          if (isFactory && !ctx.taintedFactories.has(lhs)) {
            ctx.taintedFactories.add(lhs)
            changed = true
          }
          if (
            exprReferencesTainted(node.right, { ...ctx, tainted: ctx.invokeNames }) &&
            !ctx.invokeNames.has(lhs)
          ) {
            ctx.invokeNames.add(lhs)
            changed = true
          }
        }
      }
      ts.forEachChild(node, visit)
    }
    visit(sourceFile)
  }

  // 3. 拦截桥接文件对外泄露原始 Tauri 能力、类继承或间接别名
  for (const stmt of sourceFile.statements) {
    if (ts.isExportDeclaration(stmt)) {
      if (
        stmt.moduleSpecifier &&
        ts.isStringLiteral(stmt.moduleSpecifier) &&
        isTauriModuleSpecifier(stmt.moduleSpecifier.text)
      ) {
        violations.push(
          `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, stmt, lineOffset)} 禁止对外再导出 @tauri-apps/* 模块成员`,
        )
        continue
      }
      if (stmt.exportClause && ts.isNamedExports(stmt.exportClause)) {
        for (const el of stmt.exportClause.elements) {
          const localName = el.propertyName?.text ?? el.name.text
          if (ctx.tainted.has(localName) || FORBIDDEN_RAW_EXPORTS.has(localName)) {
            violations.push(
              `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, el, lineOffset)} 禁止直接或通过别名对外导出 Tauri 底层原语 (${localName})`,
            )
          }
        }
      }
    } else if (ts.isExportAssignment(stmt)) {
      if (
        exprReferencesTainted(stmt.expression, ctx) ||
        isLeakyTauriWrapper(stmt.expression, ctx)
      ) {
        violations.push(
          `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, stmt, lineOffset)} 禁止通过 default export 泄露 Tauri 底层原语`,
        )
      }
    } else if (ts.isVariableStatement(stmt) && hasExportModifier(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        const names = []
        collectBindingNames(decl.name, names)
        for (const n of names) {
          if (ctx.tainted.has(n)) {
            violations.push(
              `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, decl, lineOffset)} 禁止通过导出变量或别名泄露 Tauri 底层原语 (${n})`,
            )
          }
        }
      }
    } else if (ts.isFunctionDeclaration(stmt) && hasExportModifier(stmt) && stmt.name) {
      if (ctx.tainted.has(stmt.name.text)) {
        violations.push(
          `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, stmt, lineOffset)} 禁止导出透传或暴露 Tauri 底层原语的函数 (${stmt.name.text})`,
        )
      }
    } else if (ts.isClassDeclaration(stmt) && hasExportModifier(stmt)) {
      if ((stmt.name && ctx.tainted.has(stmt.name.text)) || classReferencesTainted(stmt, ctx)) {
        violations.push(
          `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, stmt, lineOffset)} 禁止导出继承或暴露 Tauri 底层原语的类`,
        )
      }
    }
  }
}

function checkNonBridgeSourceFile(
  relPath,
  sourceFile,
  lineOffset,
  violations,
  isRuntimeProbe = false,
) {
  const stringConsts = collectStringConsts(sourceFile)
  if (!isRuntimeProbe) {
    checkTauriGlobals(relPath, sourceFile, lineOffset, stringConsts, violations)
  } else {
    // runtime.ts 仅允许做布尔态运行时探测，绝不允许对外泄露 __TAURI* 原语本身
    checkBridgeSourceFile(relPath, sourceFile, lineOffset, violations, true)
  }

  const visit = (node) => {
    if (ts.isImportDeclaration(node) && ts.isStringLiteral(node.moduleSpecifier)) {
      const mod = node.moduleSpecifier.text
      if (isTauriModuleSpecifier(mod)) {
        violations.push(
          `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, node, lineOffset)} 禁止直接导入 ${mod}，请统一经由 src/lib/ipc*.ts 封装调用`,
        )
      } else if (isIpcModuleSpecifier(mod) && node.importClause?.namedBindings) {
        const bindings = node.importClause.namedBindings
        if (ts.isNamedImports(bindings)) {
          for (const el of bindings.elements) {
            const orig = el.propertyName?.text ?? el.name.text
            if (FORBIDDEN_RAW_EXPORTS.has(orig)) {
              violations.push(
                `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, el, lineOffset)} 禁止从 IPC 层导入底层原语 (${orig})，请调用具名语义化封装函数`,
              )
            }
          }
        }
      }
    } else if (
      ts.isExportDeclaration(node) &&
      node.moduleSpecifier &&
      ts.isStringLiteral(node.moduleSpecifier) &&
      isTauriModuleSpecifier(node.moduleSpecifier.text)
    ) {
      violations.push(
        `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, node, lineOffset)} 禁止再导出 ${node.moduleSpecifier.text}`,
      )
    } else if (ts.isCallExpression(node)) {
      const isDynamicImport = node.expression.kind === ts.SyntaxKind.ImportKeyword
      const isRequire = ts.isIdentifier(node.expression) && node.expression.text === 'require'
      if ((isDynamicImport || isRequire) && node.arguments[0]) {
        const target = evaluateStaticString(node.arguments[0], stringConsts)
        if (target && isTauriModuleSpecifier(target)) {
          violations.push(
            `[fe:ipc-boundary] ${relPath}:${lineOf(sourceFile, node, lineOffset)} 禁止通过动态导入绕过 IPC 边界 (${target})`,
          )
        }
      }
    }
    ts.forEachChild(node, visit)
  }

  visit(sourceFile)
}

export function checkIpcBoundaryAst(relPath, content) {
  const normalized = relPath.replaceAll('\\', '/')
  const violations = []
  const isBridge = IPC_BRIDGE_FILES.has(normalized)
  const isRuntimeProbe = TAURI_RUNTIME_PROBE_FILES.has(normalized)
  const scripts = extractScripts(normalized, content)
  for (const { code, lineOffset, kind } of scripts) {
    const sourceFile = ts.createSourceFile(normalized, code, ts.ScriptTarget.Latest, true, kind)
    if (isBridge) {
      checkBridgeSourceFile(normalized, sourceFile, lineOffset, violations, false)
    } else {
      checkNonBridgeSourceFile(normalized, sourceFile, lineOffset, violations, isRuntimeProbe)
    }
  }
  return violations
}
