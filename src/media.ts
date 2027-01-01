export type Entry = { path: string; size: number; duration?: number; variant?: number; at?: number }
export type Collection = { name: string; files: Entry[] }

export const sample: Collection = {
  name: '山湖纪行',
  files: [
    { path: '视频/山湖暮色.mp4', size: 1352914698, duration: 600, variant: 0 },
    { path: '视频/林间晨光.mp4', size: 771542221, duration: 384, variant: 1 },
    { path: '视频/雪峰余晖.mkv', size: 508394201, duration: 245, variant: 2 },
    { path: '照片/晨雾.jpg', size: 5033164, variant: 1, at: 0.09 },
    { path: '照片/湖心小舟.png', size: 8388608, variant: 0, at: 0.52 },
    { path: '照片/蓝调时刻.jpg', size: 4299162, variant: 2, at: 0.93 },
    { path: '旅行手记.txt', size: 1385 },
  ],
}

export function kind(path: string) {
  if (/\.(mp4|mkv|mov|webm|avi|flv|m4v|ts|wmv|3gp|mpg|m2ts)$/i.test(path)) return 'video'
  if (/\.(png|jpe?g|webp|gif|bmp|avif|heic|tiff?)$/i.test(path)) return 'photo'
  return 'other'
}

export const basename = (path: string) => path.split('/').pop() ?? path

export function bytes(n: number) {
  const i = n > 0 ? Math.min(5, Math.floor(Math.log(n) / Math.log(1024))) : 0
  return Number((n / 1024 ** i).toFixed(i >= 3 ? 2 : 1)) + ' ' + ['B', 'KB', 'MB', 'GB', 'TB', 'PB'][i]
}
export function timestamp(seconds: number) {
  const s = Math.floor(seconds)
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60]
    .map((v) => String(v).padStart(2, '0'))
    .join(':')
}

export function plan(duration: number, percent: number, radius: number) {
  const target = (duration * Math.min(100, Math.max(0, percent))) / 100
  return { target, start: Math.max(0, target - radius), end: Math.min(duration, target + radius) }
}

// Extract only the public identifier required by the service. No URL from
// this input is used as a destination or forwarded to the native host.
export function magnetHash(raw: string): string {
  const value = raw.trim()
  if (!/^magnet:\?/i.test(value) || new TextEncoder().encode(value).length > 16384)
    throw new Error('请输入有效的 magnet:? 链接，长度不超过 16 KiB')
  const ids = new URL(value).searchParams.getAll('xt')
  for (const id of ids) {
    const match = /^urn:btih:([0-9a-f]{40}|[a-z2-7]{32})$/i.exec(id)
    if (match) return match[1]
  }
  throw new Error('未找到有效的资源标识，请使用 v1 或混合磁力链接')
}

type Folder = { name: string; children: Map<string, Folder>; entries: Entry[] }
export type Row = { id: string; name: string; depth: number; entry?: Entry; closed?: boolean }

// Build a flat, visible subset so only expanded folders produce DOM rows.
export function rows(files: Entry[], search: string, collapsed: Set<string>, filter: string) {
  const folder = (name: string): Folder => ({ name, children: new Map(), entries: [] })
  const root = folder('')
  const term = search.trim().toLowerCase()
  for (const file of files) {
    if (filter !== 'all' && kind(file.path) !== filter) continue
    if (term && !file.path.toLowerCase().includes(term)) continue
    let current = root
    for (const segment of file.path.split('/').slice(0, -1)) {
      if (!current.children.has(segment)) current.children.set(segment, folder(segment))
      current = current.children.get(segment)!
    }
    current.entries.push(file)
  }
  const list: Row[] = []
  const visit = (node: Folder, prefix: string, depth: number) => {
    for (const child of node.children.values()) {
      const id = prefix + child.name + '/'
      const closed = collapsed.has(id)
      list.push({ id, name: child.name, depth, closed })
      if (!closed) visit(child, id, depth + 1)
    }
    for (const entry of node.entries)
      list.push({ name: basename(entry.path), id: entry.path, depth, entry })
  }
  visit(root, '', 0)
  return list
}
