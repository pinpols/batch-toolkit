import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'

import type {
  ChkManifest,
  ChkVerifyResult,
  FileInspectOptions,
  FileInspectReport,
  FilePreview,
} from '@/types/toolkit'

export async function pickLocalFile(): Promise<string | null> {
  const selected = await open({ multiple: false, directory: false })
  return typeof selected === 'string' ? selected : null
}

export async function inspectFile(
  path: string,
  options: FileInspectOptions,
): Promise<FileInspectReport> {
  return invoke<FileInspectReport>('cmd_inspect_file', { path, options })
}

export async function previewLines(path: string, startLine = 1, limit = 50): Promise<FilePreview> {
  return invoke<FilePreview>('cmd_preview_lines', { path, startLine, limit })
}

export async function generateChk(path: string): Promise<[string, ChkManifest]> {
  return invoke<[string, ChkManifest]>('cmd_generate_chk', { path })
}

export async function verifyChk(
  path: string,
  chkPath: string | null = null,
): Promise<ChkVerifyResult> {
  return invoke<ChkVerifyResult>('cmd_verify_chk', { path, chkPath })
}
