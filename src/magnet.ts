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

type Diagnostics = {
  dhtRound: number
  dhtReplies: number
  peers: number
  trackers: number
  trackerReplies: number
  reconnectBlocks?: number
  system: Record<string, number>
  direct: Record<string, number>
}

type LookupFailure = { message: string; diagnostics?: Diagnostics }

export type MagnetMode = 'online' | 'bt'
type MagnetInfo = { name: string; hash: string }

export type Lookup = MagnetInfo & { mode: 'bt' } & (
  | ({ status: 'resolving'; id: number; fallback: boolean } & Progress)
  | ({ status: 'failed' } & LookupFailure)
  | { status: 'cancelled' }
)

export type OnlineSummary = {
  name: string
  size: number | null
  count: number | null
  fileType: string
}

export type OnlineLookup = MagnetInfo & { mode: 'online' } & (
  | { status: 'resolving'; id: number }
  | { status: 'summary'; summary: OnlineSummary }
  | { status: 'failed'; message: string }
  | { status: 'cancelled' }
)

export async function lookupOnline(hash: string, id: number): Promise<OnlineSummary> {
  if (!native) throw new Error('请使用 Windows 或 Android 客户端在线解析')
  // Keep the original link (including dn, tr and x.pe) out of this IPC request.
  return invoke<OnlineSummary>('lookup_online', { hash, id })
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
}

function isDiagnostics(value: unknown): value is Diagnostics {
  if (!isRecord(value)) return false
  const { dhtRound, dhtReplies, peers, trackers, trackerReplies, system, direct } = value
  return [dhtRound, dhtReplies, peers, trackers, trackerReplies].every(isCount) &&
    [system, direct].every((counts) => isRecord(counts) && Object.values(counts).every(isCount))
}

// Older hosts return just a message. Keep it usable even if counters are unavailable.
export function lookupFailure(error: unknown): LookupFailure {
  if (typeof error === 'string' && error) return { message: error }
  if (isRecord(error) && typeof error.message === 'string' && error.message) {
    const { message, diagnostics } = error
    if (!isRecord(diagnostics)) return { message }
    const { reconnectBlocks, ...counts } = diagnostics
    if (!isDiagnostics(counts)) return { message }
    if (isCount(reconnectBlocks)) counts.reconnectBlocks = reconnectBlocks
    return { message, diagnostics: counts }
  }
  return { message: '无法获取元数据，请稍后重试' }
}

export async function resolveMagnet(
  link: string,
  id: number,
  onProgress: (p: Progress) => void,
  fallbackPeers = false,
): Promise<Collection> {
  if (!native) throw new Error('请使用 Windows 或 Android 客户端解析磁力链接')
  const progress = new Channel<Progress>(onProgress)
  const raw = await invoke<ArrayBuffer | number[]>('resolve_magnet', { link, id, progress, fallbackPeers })
  try {
    return parseMetadata(new Uint8Array(raw))
  } catch {
    throw new Error('未找到可显示的文件，请检查元数据格式或文件名编码')
  }
}

export async function cancelMagnet(id: number): Promise<void> {
  if (native) await invoke('cancel_magnet', { id })
}
