type ByteRange = {
  start: number
  end: number
}

type TorrentFile = {
  path: string
  size: number
}

type ParsedInfo = {
  name: string
  files: TorrentFile[]
}

const MAX_INPUT_BYTES = 8 * 1024 * 1024
const MAX_DEPTH = 32
const MAX_ITEMS = 100_000
const MAX_FILES = 100_000
const MAX_COMPONENT_BYTES = 1024

const CHAR_I = 0x69
const CHAR_L = 0x6c
const CHAR_D = 0x64
const CHAR_E = 0x65
const CHAR_MINUS = 0x2d
const CHAR_COLON = 0x3a
const CHAR_0 = 0x30
const CHAR_9 = 0x39

function equalsAscii(bytes: Uint8Array, range: ByteRange, text: string): boolean {
  if (range.end - range.start !== text.length) return false
  for (let i = 0; i < text.length; i++) {
    if (bytes[range.start + i] !== text.charCodeAt(i)) return false
  }
  return true
}

const utf8 = new TextDecoder('utf-8', { fatal: true })

function decodeUtf8(bytes: Uint8Array, start: number, end: number): string | null {
  try {
    return utf8.decode(bytes.subarray(start, end))
  } catch {
    return null
  }
}

function isSafeComponent(component: string): boolean {
  if (component.length === 0 || component === '.' || component === '..') return false
  for (let i = 0; i < component.length; i++) {
    const code = component.charCodeAt(i)
    if (code <= 0x1f || code === 0x7f || code === 0x2f || code === 0x5c || code === 0x3a) {
      return false
    }
  }
  return true
}

function toComponents(values: (string | null)[] | null): string[] | null {
  if (values === null || values.length === 0) return null
  const parts: string[] = []
  for (const value of values) {
    if (value === null) return null
    parts.push(value)
  }
  return parts
}

class TorrentParser {
  bytes: Uint8Array
  pos = 0

  constructor(bytes: Uint8Array) {
    this.bytes = bytes
  }

  parse(): ParsedInfo {
    if (this.peekByte() !== CHAR_D) throw new Error('顶层必须是字典')
    this.pos++
    let info: ParsedInfo | null = null
    let count = 0
    for (;;) {
      const next = this.peekByte()
      if (next === -1) throw new Error('数据不完整')
      if (next === CHAR_E) {
        this.pos++
        break
      }
      if (++count > MAX_ITEMS) throw new Error('字典条目过多')
      if (next < CHAR_0 || next > CHAR_9) throw new Error('字典键格式无效')
      const key = this.readStringRange()
      if (equalsAscii(this.bytes, key, 'info')) {
        info = this.parseInfo(1)
      } else {
        this.skipValue(1)
      }
    }
    if (this.pos !== this.bytes.length) throw new Error('末尾存在多余数据')
    if (info === null) throw new Error('缺少 info 字段')
    return info
  }

  parseInfo(depth: number): ParsedInfo {
    if (depth > MAX_DEPTH) throw new Error('嵌套层级过深')
    if (this.peekByte() !== CHAR_D) throw new Error('info 字段无效')
    this.pos++
    let nameRaw: ByteRange | null = null
    let nameUtf8: ByteRange | null = null
    let length: number | null = null
    let v1Files: TorrentFile[] | null = null
    let fileTreeStart: number | null = null
    let count = 0
    for (;;) {
      const next = this.peekByte()
      if (next === -1) throw new Error('数据不完整')
      if (next === CHAR_E) {
        this.pos++
        break
      }
      if (++count > MAX_ITEMS) throw new Error('字典条目过多')
      if (next < CHAR_0 || next > CHAR_9) throw new Error('字典键格式无效')
      const key = this.readStringRange()
      const bytes = this.bytes
      if (equalsAscii(bytes, key, 'name.utf-8')) {
        nameUtf8 = this.readStringRange()
      } else if (equalsAscii(bytes, key, 'name')) {
        nameRaw = this.readStringRange()
      } else if (equalsAscii(bytes, key, 'length')) {
        length = this.readInteger()
        if (length < 0) throw new Error('文件长度无效')
      } else if (equalsAscii(bytes, key, 'files')) {
        v1Files = this.parseFileList(depth + 1)
      } else if (equalsAscii(bytes, key, 'file tree')) {
        fileTreeStart = this.pos
        this.skipValue(depth + 1)
      } else {
        this.skipValue(depth + 1)
      }
    }

    const name = this.resolveName(nameUtf8, nameRaw)
    if (v1Files !== null) {
      if (v1Files.length === 0) throw new Error('没有可用的文件')
      return { name, files: v1Files }
    }
    if (length !== null) {
      return { name, files: [{ path: name, size: length }] }
    }
    if (fileTreeStart !== null) {
      const resume = this.pos
      this.pos = fileTreeStart
      const treeFiles = this.parseFileTree(depth + 1)
      this.pos = resume
      if (treeFiles.length === 0) throw new Error('没有可用的文件')
      return { name, files: treeFiles }
    }
    throw new Error('缺少文件列表或长度')
  }

  parseFileList(depth: number): TorrentFile[] {
    if (depth > MAX_DEPTH) throw new Error('嵌套层级过深')
    if (this.peekByte() !== CHAR_L) throw new Error('文件列表格式无效')
    this.pos++
    const files: TorrentFile[] = []
    let count = 0
    for (;;) {
      const next = this.peekByte()
      if (next === -1) throw new Error('数据不完整')
      if (next === CHAR_E) {
        this.pos++
        return files
      }
      if (++count > MAX_FILES) throw new Error('文件数量过多')
      const file = this.parseFileDict(depth + 1)
      if (file !== null) files.push(file)
    }
  }

  parseFileDict(depth: number): TorrentFile | null {
    if (depth > MAX_DEPTH) throw new Error('嵌套层级过深')
    if (this.peekByte() !== CHAR_D) throw new Error('文件条目格式无效')
    this.pos++
    let size: number | null = null
    let pathRaw: (string | null)[] | null = null
    let pathUtf8: (string | null)[] | null = null
    let count = 0
    for (;;) {
      const next = this.peekByte()
      if (next === -1) throw new Error('数据不完整')
      if (next === CHAR_E) {
        this.pos++
        break
      }
      if (++count > MAX_ITEMS) throw new Error('字典条目过多')
      if (next < CHAR_0 || next > CHAR_9) throw new Error('字典键格式无效')
      const key = this.readStringRange()
      const bytes = this.bytes
      if (equalsAscii(bytes, key, 'length')) {
        size = this.readInteger()
        if (size < 0) throw new Error('文件长度无效')
      } else if (equalsAscii(bytes, key, 'path.utf-8')) {
        pathUtf8 = this.readPathList(depth + 1)
      } else if (equalsAscii(bytes, key, 'path')) {
        pathRaw = this.readPathList(depth + 1)
      } else {
        this.skipValue(depth + 1)
      }
    }
    if (size === null) throw new Error('文件缺少有效长度')
    const components = toComponents(pathUtf8) ?? toComponents(pathRaw)
    if (components === null) return null
    for (const component of components) {
      if (!isSafeComponent(component)) return null
    }
    return { path: components.join('/'), size }
  }

  readPathList(depth: number): (string | null)[] {
    if (depth > MAX_DEPTH) throw new Error('嵌套层级过深')
    if (this.peekByte() !== CHAR_L) {
      this.skipValue(depth)
      return [null]
    }
    this.pos++
    const parts: (string | null)[] = []
    let count = 0
    for (;;) {
      const next = this.peekByte()
      if (next === -1) throw new Error('数据不完整')
      if (next === CHAR_E) {
        this.pos++
        return parts
      }
      if (++count > 64) throw new Error('文件路径层级过深')
      if (next >= CHAR_0 && next <= CHAR_9) {
        const range = this.readStringRange()
        parts.push(this.decodeText(range))
      } else {
        this.skipValue(depth + 1)
        parts.push(null)
      }
    }
  }

  parseFileTree(depth: number): TorrentFile[] {
    if (depth > MAX_DEPTH) throw new Error('嵌套层级过深')
    if (this.peekByte() !== CHAR_D) throw new Error('文件树字段无效')
    this.pos++
    const files: TorrentFile[] = []
    let count = 0
    for (;;) {
      const next = this.peekByte()
      if (next === -1) throw new Error('数据不完整')
      if (next === CHAR_E) {
        this.pos++
        return files
      }
      if (++count > MAX_ITEMS) throw new Error('字典条目过多')
      if (next < CHAR_0 || next > CHAR_9) throw new Error('字典键格式无效')
      const key = this.readStringRange()
      const component = key.start === key.end ? null : this.decodeText(key)
      if (component === null || !isSafeComponent(component)) {
        this.skipValue(depth + 1)
        continue
      }
      this.parseTreeNode(depth + 1, [component], files)
    }
  }

  parseTreeNode(depth: number, prefix: string[], files: TorrentFile[]): void {
    if (depth > MAX_DEPTH) throw new Error('嵌套层级过深')
    if (this.peekByte() !== CHAR_D) throw new Error('文件树字段无效')
    this.pos++
    let count = 0
    for (;;) {
      const next = this.peekByte()
      if (next === -1) throw new Error('数据不完整')
      if (next === CHAR_E) {
        this.pos++
        return
      }
      if (++count > MAX_ITEMS) throw new Error('字典条目过多')
      if (next < CHAR_0 || next > CHAR_9) throw new Error('字典键格式无效')
      const key = this.readStringRange()
      if (key.start === key.end) {
        this.parseTreeLeaf(depth + 1, prefix, files)
        continue
      }
      const component = this.decodeText(key)
      if (component === null || !isSafeComponent(component)) {
        this.skipValue(depth + 1)
        continue
      }
      this.parseTreeNode(depth + 1, [...prefix, component], files)
    }
  }

  parseTreeLeaf(depth: number, prefix: string[], files: TorrentFile[]): void {
    if (depth > MAX_DEPTH) throw new Error('嵌套层级过深')
    if (this.peekByte() !== CHAR_D) throw new Error('文件树字段无效')
    this.pos++
    let size: number | null = null
    let count = 0
    for (;;) {
      const next = this.peekByte()
      if (next === -1) throw new Error('数据不完整')
      if (next === CHAR_E) {
        this.pos++
        break
      }
      if (++count > MAX_ITEMS) throw new Error('字典条目过多')
      if (next < CHAR_0 || next > CHAR_9) throw new Error('字典键格式无效')
      const key = this.readStringRange()
      if (equalsAscii(this.bytes, key, 'length')) {
        size = this.readInteger()
        if (size < 0) throw new Error('文件长度无效')
      } else {
        this.skipValue(depth + 1)
      }
    }
    if (size === null) throw new Error('文件缺少有效长度')
    if (files.length >= MAX_FILES) throw new Error('文件数量过多')
    files.push({ path: prefix.join('/'), size })
  }

  resolveName(utf8: ByteRange | null, raw: ByteRange | null): string {
    let name: string | null = utf8 === null ? null : this.decodeText(utf8)
    if (name === null || name.length === 0) {
      name = raw === null ? null : this.decodeText(raw)
    }
    if (name === null || name.length === 0) throw new Error('名称缺失或编码无效')
    if (!isSafeComponent(name)) throw new Error('名称包含危险路径')
    return name
  }

  decodeText(range: ByteRange): string | null {
    if (range.end - range.start > MAX_COMPONENT_BYTES) return null
    return decodeUtf8(this.bytes, range.start, range.end)
  }

  peekByte(): number {
    return this.pos < this.bytes.length ? this.bytes[this.pos]! : -1
  }

  readStringRange(): ByteRange {
    const bytes = this.bytes
    const length = bytes.length
    let pos = this.pos
    let size = 0
    let digits = 0
    for (;;) {
      if (pos >= length) throw new Error('数据不完整')
      const c = bytes[pos]!
      if (c === CHAR_COLON) break
      if (c < CHAR_0 || c > CHAR_9) throw new Error('字节串格式无效')
      const digit = c - CHAR_0
      if (digits === 0 && digit === 0) {
        if (pos + 1 >= length || bytes[pos + 1] !== CHAR_COLON) {
          throw new Error('字节串长度无效')
        }
      }
      size = size * 10 + digit
      if (size > length) throw new Error('字节串长度越界')
      digits++
      pos++
    }
    if (digits === 0) throw new Error('字节串长度无效')
    const start = pos + 1
    if (size > length - start) throw new Error('数据不完整')
    this.pos = start + size
    return { start, end: start + size }
  }

  readInteger(): number {
    const bytes = this.bytes
    const length = bytes.length
    let pos = this.pos
    if (pos >= length || bytes[pos] !== CHAR_I) throw new Error('整数格式无效')
    pos++
    let negative = false
    if (pos < length && bytes[pos] === CHAR_MINUS) {
      negative = true
      pos++
    }
    const digitsStart = pos
    let value = 0
    while (pos < length && bytes[pos] !== CHAR_E) {
      const c = bytes[pos]!
      if (c < CHAR_0 || c > CHAR_9) throw new Error('整数格式无效')
      const digit = c - CHAR_0
      if (pos === digitsStart && digit === 0 && pos + 1 < length && bytes[pos + 1] !== CHAR_E) {
        throw new Error('整数格式无效')
      }
      value = value * 10 + digit
      if (!Number.isSafeInteger(value)) throw new Error('整数超出安全范围')
      pos++
    }
    if (pos >= length) throw new Error('数据不完整')
    if (pos === digitsStart || (negative && value === 0)) throw new Error('整数格式无效')
    this.pos = pos + 1
    return negative ? -value : value
  }

  skipValue(depth: number): void {
    if (depth > MAX_DEPTH) throw new Error('嵌套层级过深')
    const next = this.peekByte()
    if (next === CHAR_I) {
      this.readInteger()
      return
    }
    if (next >= CHAR_0 && next <= CHAR_9) {
      this.readStringRange()
      return
    }
    if (next === CHAR_L) {
      this.pos++
      let count = 0
      for (;;) {
        const c = this.peekByte()
        if (c === -1) throw new Error('数据不完整')
        if (c === CHAR_E) {
          this.pos++
          return
        }
        if (++count > MAX_ITEMS) throw new Error('列表条目过多')
        this.skipValue(depth + 1)
      }
    }
    if (next === CHAR_D) {
      this.pos++
      let count = 0
      for (;;) {
        const c = this.peekByte()
        if (c === -1) throw new Error('数据不完整')
        if (c === CHAR_E) {
          this.pos++
          return
        }
        if (++count > MAX_ITEMS) throw new Error('字典条目过多')
        if (c < CHAR_0 || c > CHAR_9) throw new Error('字典键格式无效')
        this.readStringRange()
        this.skipValue(depth + 1)
      }
    }
    if (next === -1) throw new Error('数据不完整')
    throw new Error('数据格式无效')
  }
}

function checkedParser(bytes: Uint8Array): TorrentParser {
  if (!(bytes instanceof Uint8Array)) throw new Error('输入不是字节数组')
  if (bytes.length === 0) throw new Error('数据为空')
  if (bytes.length > MAX_INPUT_BYTES) throw new Error('文件超过 8 MiB 限制')
  return new TorrentParser(bytes)
}

export function parseTorrent(bytes: Uint8Array): ParsedInfo {
  return checkedParser(bytes).parse()
}

// BEP 9 supplies the verified info dictionary without a top-level torrent wrapper.
export function parseMetadata(bytes: Uint8Array): ParsedInfo {
  const parser = checkedParser(bytes)
  const info = parser.parseInfo(1)
  if (parser.pos !== bytes.length) throw new Error('元数据末尾存在多余数据')
  return info
}
