export interface CronParseResult {
  valid: boolean
  error?: string
  description: string
  nextRuns: string[]
}

export interface BatchWindowItem {
  id: string
  name: string
  start: string // HH:mm
  end: string // HH:mm
}

export interface WindowOverlapPair {
  a: string
  b: string
  overlapMinutes: number
  rangeText: string
}

function parseField(field: string, min: number, max: number): Set<number> | null {
  const out = new Set<number>()
  const normalized = field.trim()
  if (!normalized) return null

  for (const part of normalized.split(',')) {
    const token = part.trim()
    if (!token) return null
    if (token === '*' || token === '?') {
      for (let i = min; i <= max; i += 1) out.add(i)
      continue
    }

    const [rangePart, stepPart] = token.split('/')
    const step = stepPart !== undefined ? Number(stepPart) : 1
    if (!Number.isInteger(step) || step <= 0) return null

    if (rangePart === '*' || rangePart === '?') {
      for (let i = min; i <= max; i += step) out.add(i)
      continue
    }

    if (rangePart.includes('-')) {
      const [sRaw, eRaw] = rangePart.split('-')
      const start = Number(sRaw)
      const end = Number(eRaw)
      if (
        !Number.isInteger(start) ||
        !Number.isInteger(end) ||
        start < min ||
        end > max ||
        start > end
      ) {
        return null
      }
      for (let i = start; i <= end; i += step) out.add(i)
    } else {
      const val = Number(rangePart)
      if (!Number.isInteger(val) || val < min || val > max) return null
      if (stepPart !== undefined) {
        for (let i = val; i <= max; i += step) out.add(i)
      } else {
        out.add(val)
      }
    }
  }
  return out.size > 0 ? out : null
}

function formatDateTime(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

function describeCron(
  minStr: string,
  hourStr: string,
  domStr: string,
  monStr: string,
  dowStr: string,
): string {
  const parts: string[] = []
  if (monStr !== '*' && monStr !== '?') parts.push(`每年 ${monStr} 月`)
  if (dowStr !== '*' && dowStr !== '?') parts.push(`周 ${dowStr}`)
  else if (domStr !== '*' && domStr !== '?') parts.push(`每月 ${domStr} 日`)
  else parts.push('每天')

  if (hourStr === '*') parts.push('每小时')
  else if (hourStr.startsWith('*/')) parts.push(`每隔 ${hourStr.slice(2)} 小时`)
  else parts.push(`${hourStr} 点`)

  if (minStr === '*') parts.push('每分钟')
  else if (minStr.startsWith('*/')) parts.push(`每隔 ${minStr.slice(2)} 分钟`)
  else parts.push(`${minStr} 分`)

  return `${parts.join(' ')} 触发`
}

/**
 * 纯离线解析 5 位（标准 Cron）或 6 位（Spring/Quartz 带秒 Cron）表达式，并推演未来 N 次触发时间。
 */
export function evaluateCronExpression(
  expr: string,
  count = 8,
  fromDate = new Date(),
): CronParseResult {
  const fields = expr.trim().split(/\s+/).filter(Boolean)
  if (fields.length !== 5 && fields.length !== 6) {
    return {
      valid: false,
      error: '请输入 5 位标准 Cron（分 时 日 月 周）或 6 位 Spring Cron（秒 分 时 日 月 周）',
      description: '',
      nextRuns: [],
    }
  }

  const hasSec = fields.length === 6
  const secStr = hasSec ? fields[0] : '0'
  const minStr = fields[hasSec ? 1 : 0]
  const hourStr = fields[hasSec ? 2 : 1]
  const domStr = fields[hasSec ? 3 : 2]
  const monStr = fields[hasSec ? 4 : 3]
  const dowStr = fields[hasSec ? 5 : 4]

  const secs = parseField(secStr, 0, 59)
  const mins = parseField(minStr, 0, 59)
  const hours = parseField(hourStr, 0, 23)
  const doms = parseField(domStr, 1, 31)
  const mons = parseField(monStr, 1, 12)
  const dows = parseField(dowStr.replace(/\b7\b/g, '0'), 0, 6)

  if (!secs || !mins || !hours || !doms || !mons || !dows) {
    return {
      valid: false,
      error: '表达式字段范围或步长格式非法，请检查数字区间与通配符',
      description: '',
      nextRuns: [],
    }
  }

  const targetCount = Math.max(1, Math.min(20, count))
  const nextRuns: string[] = []
  const cursor = new Date(fromDate.getTime())
  cursor.setMilliseconds(0)
  cursor.setMinutes(cursor.getMinutes() + 1, 0, 0)

  const firstSec = Math.min(...secs)
  // 最多向前推演 366 天（按分钟步进），确保恒定低耗时
  const maxIterations = 366 * 24 * 60
  for (let i = 0; i < maxIterations && nextRuns.length < targetCount; i += 1) {
    const mon = cursor.getMonth() + 1
    if (!mons.has(mon)) {
      cursor.setMonth(cursor.getMonth() + 1, 1)
      cursor.setHours(0, 0, 0, 0)
      continue
    }
    const dom = cursor.getDate()
    const dow = cursor.getDay()
    const domAny = domStr === '*' || domStr === '?'
    const dowAny = dowStr === '*' || dowStr === '?'
    const dayMatches =
      domAny && dowAny
        ? true
        : domAny
          ? dows.has(dow)
          : dowAny
            ? doms.has(dom)
            : doms.has(dom) || dows.has(dow)

    if (!dayMatches) {
      cursor.setDate(cursor.getDate() + 1)
      cursor.setHours(0, 0, 0, 0)
      continue
    }
    if (!hours.has(cursor.getHours())) {
      cursor.setHours(cursor.getHours() + 1, 0, 0, 0)
      continue
    }
    if (!mins.has(cursor.getMinutes())) {
      cursor.setMinutes(cursor.getMinutes() + 1, 0, 0)
      continue
    }
    const hit = new Date(cursor.getTime())
    hit.setSeconds(firstSec)
    nextRuns.push(formatDateTime(hit))
    cursor.setMinutes(cursor.getMinutes() + 1, 0, 0)
  }

  return {
    valid: true,
    description: describeCron(minStr, hourStr, domStr, monStr, dowStr),
    nextRuns,
  }
}

export function timeToMinutes(hhmm: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm.trim())
  if (!m) return null
  const h = Number(m[1])
  const min = Number(m[2])
  if (h < 0 || h > 24 || min < 0 || min > 59 || (h === 24 && min > 0)) return null
  return h * 60 + min
}

function minutesToTime(total: number): string {
  const h = Math.floor(total / 60)
  const m = total % 60
  return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}`
}

/**
 * 检测多个批处理时间窗口之间是否存在重叠（支持跨午夜窗口自动拆分）。
 */
export function detectWindowOverlaps(windows: BatchWindowItem[]): WindowOverlapPair[] {
  const segments: Array<{ name: string; start: number; end: number }> = []
  for (const w of windows) {
    const s = timeToMinutes(w.start)
    const e = timeToMinutes(w.end)
    if (s === null || e === null || s === e) continue
    if (s < e) {
      segments.push({ name: w.name, start: s, end: e })
    } else {
      segments.push({ name: w.name, start: s, end: 1440 })
      segments.push({ name: w.name, start: 0, end: e })
    }
  }

  const overlaps: WindowOverlapPair[] = []
  for (let i = 0; i < segments.length; i += 1) {
    for (let j = i + 1; j < segments.length; j += 1) {
      const a = segments[i]
      const b = segments[j]
      if (a.name === b.name) continue
      const os = Math.max(a.start, b.start)
      const oe = Math.min(a.end, b.end)
      if (os < oe) {
        overlaps.push({
          a: a.name,
          b: b.name,
          overlapMinutes: oe - os,
          rangeText: `${minutesToTime(os)} ~ ${minutesToTime(oe)}`,
        })
      }
    }
  }
  return overlaps
}
