import type { OttokSchemaContract } from '@/types/toolkit'

export const MOCK_TOTAL_LINES = 120_000
export const MOCK_BYTE_SIZE = 2_400_000
const MOCK_FILES_KEY = 'ottok.mock.files'

export function readMockStorage(key: string): string | null {
  try {
    return window.localStorage.getItem(key)
  } catch {
    return null
  }
}

export function writeMockStorage(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value)
  } catch {
    // 浏览器隐私模式或受限存储环境忽略
  }
}

function readFileStore(): Record<string, string> {
  const raw = readMockStorage(MOCK_FILES_KEY)
  if (!raw) return {}
  try {
    const parsed = JSON.parse(raw) as unknown
    return parsed && typeof parsed === 'object' ? (parsed as Record<string, string>) : {}
  } catch {
    return {}
  }
}

export function fileNameOf(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() || path || 'sample.csv'
}

export function mockSha256(seedText: string): string {
  let seed = 2166136261
  let out = ''
  for (let i = 0; i < 64; i += 1) {
    const code = seedText.length > 0 ? seedText.charCodeAt(i % seedText.length) : 0
    seed = (Math.imul(seed, 33) + code + i) >>> 0
    out += (seed & 15).toString(16)
  }
  return out
}

export function mockSchemaContract(name: string, delimiter: string): OttokSchemaContract {
  return {
    schemaVersion: 'ottok-schema-v1',
    name,
    description: '浏览器模拟 IPC 推导的字段规则模板',
    delimiter,
    csvQuoted: true,
    hasHeader: true,
    amountColumn: 3,
    trailer: null,
    columnRules: [
      {
        columnIndex: 0,
        name: 'id',
        required: true,
        minLen: 1,
        maxLen: 16,
        numericOnly: true,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 1,
        name: 'name',
        required: true,
        minLen: 1,
        maxLen: 64,
        numericOnly: false,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 2,
        name: 'phone',
        required: false,
        minLen: null,
        maxLen: 20,
        numericOnly: false,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 3,
        name: 'amount',
        required: true,
        minLen: null,
        maxLen: null,
        numericOnly: true,
        isoDate: false,
        allowedValues: [],
      },
      {
        columnIndex: 4,
        name: 'city',
        required: false,
        minLen: null,
        maxLen: 32,
        numericOnly: false,
        isoDate: false,
        allowedValues: ['北京', '上海', '深圳'],
      },
    ],
  }
}

export function mockPickLocalDirectory(): string {
  return '/mock/orders-dir'
}

export function mockPickSavePath(defaultPath?: string): string {
  const name = defaultPath ? fileNameOf(defaultPath) : 'ottok-export.txt'
  return `/mock/out/${name}`
}

export function mockReadTextFile(path: string): string {
  const stored = readFileStore()[path]
  if (stored != null) return stored
  return JSON.stringify(mockSchemaContract('orders_2026_12', ','), null, 2)
}

export function mockWriteTextFile(path: string, content: string): void {
  const store = readFileStore()
  store[path] = content
  writeMockStorage(MOCK_FILES_KEY, JSON.stringify(store))
}
