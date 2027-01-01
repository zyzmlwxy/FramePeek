import { invoke, isTauri } from '@tauri-apps/api/core'

export const native = isTauri()

export type OnlineSummary = {
  name: string
  size: number | null
  count: number | null
  fileType: string
  screenshotCount: number
  screenshotIssue: 'none' | 'blocked' | 'invalid' | null
  externalScreenshots: number[]
}

export type OnlineLookup =
  | { status: 'resolving'; id: number; hash: string }
  | { status: 'summary'; id: number; summary: OnlineSummary }
  | { status: 'failed'; message: string; hash: string }
  | { status: 'cancelled'; hash: string }

export async function lookupOnline(hash: string, id: number): Promise<OnlineSummary> {
  if (!native) throw new Error('请使用 Windows 或 Android 客户端在线解析')
  // Keep the original link (including dn, tr and x.pe) out of this IPC request.
  const { name, size, count, fileType, screenshotCount, screenshotIssue, externalScreenshots } =
    await invoke<OnlineSummary>('lookup_online', { hash, id })
  const valid = Number.isInteger(screenshotCount) && screenshotCount > 0 && screenshotCount <= 12
  return {
    name, size, count, fileType, screenshotIssue,
    screenshotCount: valid ? screenshotCount : 0,
    externalScreenshots: Array.isArray(externalScreenshots) ? externalScreenshots : [],
  }
}

export async function cancelMagnet(id: number): Promise<void> {
  if (native) await invoke('cancel_magnet', { id })
}

export async function loadScreenshot(queryId: number, index: number, id: number, allowExternal: boolean): Promise<string> {
  const src = await invoke<string>('load_screenshot', {
    queryId, index, id, ...(allowExternal ? { allowExternal: true } : {}),
  })
  // The Rust host owns the URLs. Only its bounded, inline raster image can reach <img>.
  const maxLength = 4 * Math.ceil((2 * 1024 * 1024) / 3) + 'data:image/jpeg;base64,'.length
  if (typeof src !== 'string' || src.length > maxLength ||
      !/^data:image\/(?:jpeg|png|webp);base64,[A-Za-z0-9+/]+={0,2}$/.test(src)) {
    throw new Error('无效的截图数据')
  }
  return src
}

export async function cancelScreenshot(queryId: number, id: number): Promise<void> {
  await invoke('cancel_screenshot', { queryId, id })
}
