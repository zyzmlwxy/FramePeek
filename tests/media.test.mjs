import test from 'node:test'
import assert from 'node:assert/strict'
import { magnetHash, plan, rows, sample, timestamp } from '../src/media.ts'

test('seek windows use duration and are clamped at both ends', () => {
  assert.deepEqual(plan(600, 62, 5), { target: 372, start: 367, end: 377 })
  assert.deepEqual(plan(3, 0, 5), { target: 0, start: 0, end: 3 })
  assert.deepEqual(plan(600, 100, 5), { target: 600, start: 595, end: 600 })
  assert.equal(timestamp(367), '00:06:07')
})

const hash = 'ab'.repeat(20)
const prefix = 'magnet:?xt=urn:btih:'

test('查询只提取 v1 标识，丢弃名称、Tracker、凭据和指定节点', () => {
  const link = prefix + hash + '&dn=山湖&tr=https%3A%2F%2Ftracker.invalid%2Fprivate&x.pe=127.0.0.1:1234'
  assert.equal(magnetHash(link), hash)
  assert.equal(magnetHash('  ' + link + '  '), hash)
  assert.equal(magnetHash('MAGNET:?xt=URN:BTIH:' + 'A'.repeat(32)), 'A'.repeat(32))
})

test('混合链接仅取首个有效 v1 标识，纯 v2 不提交', () => {
  const link = 'magnet:?xt=urn:btmh:1220' + 'c'.repeat(64)
  assert.throws(() => magnetHash(link))
  assert.equal(magnetHash(link + '&xt=urn%3Abtih%3A' + hash + '&xt=urn:btih:' + '7'.repeat(32)), hash)
})

test('不接受外部 URL、参数注入或无效的标识', () => {
  for (const text of [
    '', hash, 'https://example.invalid/?xt=urn:btih:' + hash,
    prefix + 'short', prefix + 'g'.repeat(40), prefix + '8'.repeat(32),
    prefix + hash + '%26tr%3Dextra', 'magnet:?dn=xt%3Durn:btih:' + hash,
  ]) {
    assert.throws(() => magnetHash(text))
  }
})

test('输入长度限制按 UTF-8 字节计算', () => {
  const link = prefix + hash + '&dn='
  assert.equal(magnetHash(link.padEnd(16384, 'a')), hash)
  assert.throws(() => magnetHash(link + '山'.repeat(6000)))
})

test('collapse folders and filter sample by name or type', () => {
  assert.equal(rows(sample.files, '', new Set(['视频/']), 'all').filter((r) => r.entry).length, 4)
  assert.equal(rows(sample.files, '蓝调', new Set(), 'photo')[1].name, '蓝调时刻.jpg')
  assert.equal(rows(sample.files, '', new Set(), 'video').length, 4)
})
