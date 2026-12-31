import test from 'node:test'
import assert from 'node:assert/strict'
import { parseMetadata, parseTorrent } from '../src/torrent.ts'

const encoder = new TextEncoder()

function ascii(text) {
  return encoder.encode(text)
}

function concat(...parts) {
  const chunks = parts.map((part) => (typeof part === 'string' ? ascii(part) : part))
  const total = chunks.reduce((sum, chunk) => sum + chunk.length, 0)
  const out = new Uint8Array(total)
  let offset = 0
  for (const chunk of chunks) {
    out.set(chunk, offset)
    offset += chunk.length
  }
  return out
}

function bencode(value) {
  if (typeof value === 'number') return ascii(`i${value}e`)
  if (typeof value === 'string') {
    const data = encoder.encode(value)
    return concat(String(data.length), ':', data)
  }
  if (value instanceof Uint8Array) {
    return concat(String(value.length), ':', value)
  }
  if (Array.isArray(value)) {
    return concat('l', ...value.map(bencode), 'e')
  }
  const keys = Object.keys(value).sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)))
  return concat('d', ...keys.flatMap((key) => [bencode(key), bencode(value[key])]), 'e')
}

function pieces(size, fillByte = 0xff) {
  return new Uint8Array(size).fill(fillByte)
}

test('磁力元数据与本地种子使用相同的目录和路径检查', () => {
  const info = {
    name: '山林',
    files: [
      { path: ['影像', '湖.mp4'], length: 42 },
      { path: ['..', '越界.jpg'], length: 87 },
      { path: ['照片', '清晨.png'], length: 123 },
    ],
    pieces: pieces(32768),
  }
  const bytes = bencode(info)
  const result = parseMetadata(bytes)
  assert.deepEqual(result, parseTorrent(bencode({ info })))
  assert.deepEqual(result.files.map((f) => f.path), ['影像/湖.mp4', '照片/清晨.png'])
  assert.throws(() => parseMetadata(concat(bytes, '4:info', bytes)))
  assert.throws(() => parseMetadata(bytes.slice(0, -1)))
  assert.throws(() => parseMetadata(new Uint8Array(8 * 1024 ** 2 + 1)))
})

test('单文件 v1：name.utf-8 优先，raw name 为非法 GBK 字节', () => {
  const rawName = new Uint8Array([0xc4, 0xe3, 0xba, 0xc3]) // GBK 字节，不是合法 UTF-8
  const torrent = bencode({
    announce: 'http://tracker.invalid/announce',
    info: {
      length: 12_345_678,
      'name.utf-8': '测试影片.mkv',
      name: rawName,
      'piece length': 262_144,
      pieces: pieces(64),
    },
  })

  assert.deepEqual(parseTorrent(torrent), {
    name: '测试影片.mkv',
    files: [{ path: '测试影片.mkv', size: 12_345_678 }],
  })
})

test('单文件：缺少 .utf-8 时使用合法的 UTF-8 name', () => {
  const torrent = bencode({
    info: { length: 0, name: '空文件.txt', 'piece length': 16_384, pieces: pieces(0) },
  })

  assert.deepEqual(parseTorrent(torrent), {
    name: '空文件.txt',
    files: [{ path: '空文件.txt', size: 0 }],
  })
})

test('多文件 v1：路径相对根目录，path.utf-8 优先并支持中文', () => {
  const rawDir = new Uint8Array([0xff, 0xfe]) // 非 UTF-8
  const torrent = bencode({
    info: {
      files: [
        {
          length: 100,
          path: [rawDir, 'a.txt'],
          'path.utf-8': ['目录', '甲.txt'],
        },
        {
          length: 0,
          path: ['空文件.bin'],
        },
        {
          length: 50,
          path: ['raw-dir', 'b.txt'],
          'path.utf-8': ['优先目录', '乙.txt'],
        },
        {
          length: 7,
          path: ['中文目录', '丙.txt'],
        },
      ],
      name: new Uint8Array([0xc4, 0xe3]),
      'name.utf-8': '我的合集',
      'piece length': 16_384,
      pieces: pieces(4),
    },
  })

  assert.deepEqual(parseTorrent(torrent), {
    name: '我的合集',
    files: [
      { path: '目录/甲.txt', size: 100 },
      { path: '空文件.bin', size: 0 },
      { path: '优先目录/乙.txt', size: 50 },
      { path: '中文目录/丙.txt', size: 7 },
    ],
  })
})

test('hybrid(v1+v2)：读取 v1 文件列表，大块 pieces 不解码', () => {
  const largePieces = new Uint8Array(1024 * 1024).fill(0xff) // 非 UTF-8 的大块二进制
  const torrent = bencode({
    announce: 'http://tracker.invalid/announce',
    info: {
      'file tree': {
        '视频.mkv': {
          '': { length: 999, 'pieces root': new Uint8Array(32).fill(0xab) },
        },
      },
      files: [{ length: 999, path: ['视频.mkv'] }],
      'meta version': 2,
      name: '混合种子',
      'piece length': 16_384,
      pieces: largePieces,
    },
    'piece layers': { key: new Uint8Array(64).fill(0xcd) },
  })

  assert.deepEqual(parseTorrent(torrent), {
    name: '混合种子',
    files: [{ path: '视频.mkv', size: 999 }],
  })
})

test('仅含 file tree 时回退解析 v2 文件树，并跳过危险子树', () => {
  const torrent = bencode({
    info: {
      'file tree': {
        '..': {
          '逃逸.txt': { '': { length: 1 } },
        },
        docs: {
          '说明.txt': { '': { length: 12, 'pieces root': new Uint8Array(32) } },
          nested: {
            '深层.bin': { '': { length: 34 } },
          },
        },
        '根文件.txt': { '': { length: 5 } },
      },
      'meta version': 2,
      name: 'v2合集',
      'piece length': 16_384,
    },
  })

  assert.deepEqual(parseTorrent(torrent), {
    name: 'v2合集',
    files: [
      { path: 'docs/nested/深层.bin', size: 34 },
      { path: 'docs/说明.txt', size: 12 },
      { path: '根文件.txt', size: 5 },
    ],
  })
})

test('跳过危险或无效路径，保留安全文件', () => {
  const torrent = bencode({
    info: {
      files: [
        { length: 1, path: ['../secret.txt'] },
        { length: 2, path: ['..', 'secret.txt'] },
        { length: 3, path: ['/etc/passwd'] },
        { length: 4, path: ['C:\\Windows\\win.ini'] },
        { length: 5, path: ['dir', '..', 'escape.txt'] },
        { length: 6, path: ['a/b.txt'] },
        { length: 7, path: ['ok', '', 'x.txt'] },
        { length: 8, path: ['.'] },
        { length: 9, path: ['nul\0byte.txt'] },
        { length: 10, path: ['safe-from-raw.txt'], 'path.utf-8': ['../优先危险.txt'] },
        { length: 11, path: [new Uint8Array([0xff, 0xfe])] },
        { length: 12, path: [] },
        { length: 13 },
        { length: 21, path: ['docs', '说明.txt'] },
        { length: 22, path: ['a.bin'] },
        { length: 23, path: ['ignored.txt'], 'path.utf-8': ['真正', '优先/路径.txt'] },
        { length: 24, path: ['ignored.txt'], 'path.utf-8': ['真正', '优先.txt'] },
      ],
      name: '安全测试',
      'piece length': 16_384,
      pieces: pieces(20),
    },
  })

  assert.deepEqual(parseTorrent(torrent), {
    name: '安全测试',
    files: [
      { path: 'docs/说明.txt', size: 21 },
      { path: 'a.bin', size: 22 },
      { path: '真正/优先.txt', size: 24 },
    ],
  })

  const allBad = bencode({
    info: {
      files: [
        { length: 1, path: ['../a'] },
        { length: 2, path: ['/abs'] },
      ],
      name: '全危险',
      'piece length': 16_384,
      pieces: pieces(0),
    },
  })
  assert.throws(() => parseTorrent(allBad), /没有可用的文件/)
})

test('危险名称被拒绝', () => {
  const singleBad = bencode({
    info: { length: 1, name: '../evil.txt', 'piece length': 16_384, pieces: pieces(0) },
  })
  assert.throws(() => parseTorrent(singleBad), /名称包含危险路径/)

  const rootBad = bencode({
    info: {
      files: [{ length: 1, path: ['ok.txt'] }],
      name: 'C:\\evil',
      'piece length': 16_384,
      pieces: pieces(0),
    },
  })
  assert.throws(() => parseTorrent(rootBad), /名称包含危险路径/)
})

test('拒绝负数、缺失或无效的文件长度', () => {
  const negativeMulti = bencode({
    info: {
      files: [
        { length: 10, path: ['ok.txt'] },
        { length: -1, path: ['bad.txt'] },
      ],
      name: '负数',
      'piece length': 16_384,
      pieces: pieces(0),
    },
  })
  assert.throws(() => parseTorrent(negativeMulti), /文件长度无效/)

  const negativeSingle = bencode({
    info: { length: -5, name: '负数.bin', 'piece length': 16_384, pieces: pieces(0) },
  })
  assert.throws(() => parseTorrent(negativeSingle), /文件长度无效/)

  const missing = bencode({
    info: {
      files: [{ path: ['bad.txt'] }],
      name: '缺长度',
      'piece length': 16_384,
      pieces: pieces(0),
    },
  })
  assert.throws(() => parseTorrent(missing), /文件缺少有效长度/)

  const wrongType = ascii(
    'd4:infod5:filesld4:pathl5:a.txte6:length3:abcee4:name1:x12:piece lengthi1e6:pieces0:ee',
  )
  assert.throws(() => parseTorrent(wrongType), /整数格式无效/)

  const emptyFiles = bencode({
    info: { files: [], name: '空列表', 'piece length': 16_384, pieces: pieces(0) },
  })
  assert.throws(() => parseTorrent(emptyFiles), /没有可用的文件/)
})

test('输入大小上限 8 MiB', () => {
  assert.throws(() => parseTorrent(new Uint8Array(8 * 1024 * 1024 + 1)), /8 MiB/)
  assert.doesNotThrow(() =>
    parseTorrent(
      bencode({
        info: { length: 1, name: 'ok', 'piece length': 16_384, pieces: pieces(0) },
      }),
    ),
  )
})

test('嵌套深度限制', () => {
  let deep = 'i0e'
  for (let i = 0; i < 40; i++) deep = `l${deep}e`
  const torrent = concat(
    'd4:deep',
    deep,
    '4:infod6:lengthi1e4:name2:ok12:piece lengthi16384e6:pieces0:ee',
  )
  assert.throws(() => parseTorrent(torrent), /嵌套层级过深/)
})

test('条目数量限制：列表条目', () => {
  const hugeList = concat('l', ascii('i0e'.repeat(100_001)), 'e')
  const torrent = concat(
    'd4:deep',
    hugeList,
    '4:infod6:lengthi1e4:name2:ok12:piece lengthi16384e6:pieces0:ee',
  )
  assert.throws(() => parseTorrent(torrent), /列表条目过多/)
})

test('数量限制：文件数量超过 100000', () => {
  const entry = bencode({ length: 1, path: ['a'] })
  const repeated = Buffer.concat(Array.from({ length: 100_001 }, () => entry))
  const torrent = concat('d4:infod5:filesl', repeated, 'e4:name1:x12:piece lengthi16384e6:pieces0:ee')
  assert.throws(() => parseTorrent(torrent), /文件数量过多/)
})

test('拒绝畸形 bencode 和无效名称', () => {
  assert.throws(() => parseTorrent(new Uint8Array(0)), /数据为空/)
  assert.throws(() => parseTorrent('not bytes'), /输入不是字节数组/)
  assert.throws(() => parseTorrent(ascii('le')), /顶层必须是字典/)
  assert.throws(() => parseTorrent(ascii('de')), /缺少 info 字段/)
  assert.throws(
    () =>
      parseTorrent(
        bencode({ info: { length: 1, name: 'ok', 'piece length': 1, pieces: pieces(0) } }).slice(0, -1),
      ),
    /数据不完整|末尾存在多余数据/,
  )
  assert.throws(
    () =>
      parseTorrent(
        concat(bencode({ info: { length: 1, name: 'ok', 'piece length': 1, pieces: pieces(0) } }), 'x'),
      ),
    /末尾存在多余数据/,
  )
  assert.throws(() => parseTorrent(ascii('d4:infod6:lengthi1e4:name03:abcee')), /字节串长度/)
  assert.throws(
    () => parseTorrent(ascii('d4:infod6:lengthi01e4:name1:a12:piece lengthi1e6:pieces0:ee')),
    /整数格式无效/,
  )
  assert.throws(
    () =>
      parseTorrent(
        bencode({
          info: { length: 1, name: new Uint8Array([0xff, 0xfe]), 'piece length': 1, pieces: pieces(0) },
        }),
      ),
    /名称缺失或编码无效/,
  )
  assert.throws(
    () => parseTorrent(ascii('d4:infod6:lengthi1e4:name1:a12:piece lengthi1e6:pieces5:abcee')),
    /数据不完整|字节串长度/,
  )
})

test('接受合法的 Uint8Array 子视图（byteOffset 非零）', () => {
  const source = bencode({
    info: { length: 42, name: '子视图.bin', 'piece length': 16_384, pieces: pieces(0) },
  })
  const padded = concat(new Uint8Array([1, 2, 3, 4]), source, new Uint8Array([9, 9]))
  const view = padded.subarray(4, 4 + source.length)
  assert.deepEqual(parseTorrent(view), {
    name: '子视图.bin',
    files: [{ path: '子视图.bin', size: 42 }],
  })
})

test('限制异常的路径组件数量', () => {
  const files = [{ length: 1, path: Array(65).fill('a') }]
  assert.throws(() => parseTorrent(bencode({ info: { name: 'folder', files } })), /路径层级过深/)
})
