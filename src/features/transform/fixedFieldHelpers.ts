import type { FixedFieldSpec } from '@/types/ops'

/** 定长/二进制字段表默认模板，供列对齐与 .bin 互转共享。 */
export function createDefaultFixedFields(): FixedFieldSpec[] {
  return [
    { name: 'acct_no', width: 16, align: 'LEFT', padChar: ' ' },
    { name: 'cust_name', width: 12, align: 'LEFT', padChar: ' ' },
    { name: 'amount', width: 12, align: 'RIGHT', padChar: '0' },
  ]
}

export function sanitizeFixedFields(fields: FixedFieldSpec[]): FixedFieldSpec[] {
  return fields.map((f) => ({
    ...f,
    name: f.name.trim() || 'col',
    width: Math.max(1, Math.floor(f.width || 1)),
    padChar: f.padChar && f.padChar.length > 0 ? f.padChar.charAt(0) : ' ',
  }))
}

export function appendFixedField(prev: FixedFieldSpec[]): FixedFieldSpec[] {
  return [
    ...prev,
    {
      name: `col_${prev.length + 1}`,
      width: 10,
      align: 'LEFT',
      padChar: ' ',
    },
  ]
}

export function removeFixedFieldAt(prev: FixedFieldSpec[], idx: number): FixedFieldSpec[] {
  return prev.length > 1 ? prev.filter((_, i) => i !== idx) : prev
}

export function patchFixedFieldAt(
  prev: FixedFieldSpec[],
  idx: number,
  patch: Partial<FixedFieldSpec>,
): FixedFieldSpec[] {
  return prev.map((f, i) => (i === idx ? { ...f, ...patch } : f))
}
