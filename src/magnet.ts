import { invoke, isTauri } from '@tauri-apps/api/core'

export const native = isTauri()

export type OnlineSummary = {
  name: string
  size: number | null
  count: number | null
  fileType: string
}

export type OnlineLookup =
  | { status: 'resolving'; id: number; hash: string }
  | { status: 'summary'; summary: OnlineSummary }
  | { status: 'failed'; message: string; hash: string }
  | { status: 'cancelled'; hash: string }

export async function lookupOnline(hash: string, id: number): Promise<OnlineSummary> {
  if (!native) throw new Error('请使用 Windows 或 Android 客户端在线解析')
  // Keep the original link (including dn, tr and x.pe) out of this IPC request.
  return invoke<OnlineSummary>('lookup_online', { hash, id })
}

export async function cancelMagnet(id: number): Promise<void> {
  if (native) await invoke('cancel_magnet', { id })
}
