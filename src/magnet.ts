import { Channel, invoke, isTauri } from '@tauri-apps/api/core'
import type { Collection } from './media'
import { parseMetadata } from './torrent'

export const native = isTauri()

export async function supportsPeerFallback(): Promise<boolean> {
  if (!native) return false
  return invoke<boolean>('supports_peer_fallback').catch(() => false)
}

export type Progress = {
  phase: 'discovering' | 'connecting' | 'metadata'
  direct: boolean
  peers: number
  received: number
  total: number
  dhtRound?: number
  dhtReplies?: number
}

export type Lookup = { name: string; hash: string } & (
  | ({ status: 'resolving'; id: number; fallback: boolean } & Progress)
  | { status: 'failed'; message: string }
  | { status: 'cancelled' }
)

export async function resolveMagnet(
  link: string,
  id: number,
  onProgress: (p: Progress) => void,
  fallbackPeers = false,
): Promise<Collection> {
  if (!native) throw new Error('请使用 Windows 或 Android 客户端解析磁力链接')
  const progress = new Channel<Progress>(onProgress)
  let raw: ArrayBuffer | number[]
  try {
    raw = await invoke('resolve_magnet', { link, id, progress, fallbackPeers })
  } catch (err) {
    throw new Error(typeof err === 'string' ? err : '无法获取元数据，请稍后重试')
  }
  try {
    return parseMetadata(new Uint8Array(raw))
  } catch {
    throw new Error('未找到可显示的文件，请检查元数据格式或文件名编码')
  }
}

export async function cancelMagnet(id: number): Promise<void> {
  if (native) await invoke('cancel_magnet', { id })
}
