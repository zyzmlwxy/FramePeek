import test from 'node:test'
import assert from 'node:assert/strict'
import { inspectMagnet, plan, rows, sample, timestamp } from '../src/media.ts'

test('seek windows use duration and are clamped at both ends', () => {
  assert.deepEqual(plan(600, 62, 5), { target: 372, start: 367, end: 377 })
  assert.deepEqual(plan(3, 0, 5), { target: 0, start: 0, end: 3 })
  assert.deepEqual(plan(600, 100, 5), { target: 600, start: 595, end: 600 })
  assert.equal(timestamp(367), '00:06:07')
})

test('inspect only the magnet display name and hash, never return trackers', () => {
  const hash = 'ab'.repeat(20)
  assert.deepEqual(inspectMagnet('magnet:?xt=urn:btih:' + hash + '&dn=山湖&tr=private'), {
    name: '山湖',
    hash,
  })
  assert.throws(() => inspectMagnet('magnet:?xt=urn:btih:short'))
  assert.throws(() => inspectMagnet('https://example.org/'))
})

test('prefer v1 identifiers in hybrid links and keep v2-only links identifiable', () => {
  const hash = 'ab'.repeat(20)
  const v2 = '1220' + 'c'.repeat(64)
  const link = 'magnet:?xt=urn:btmh:' + v2
  assert.equal(inspectMagnet(link).hash, v2)
  assert.equal(inspectMagnet(link + '&xt=urn%3Abtih%3A' + hash).hash, hash)
  assert.equal(inspectMagnet('MAGNET:?xt=urn:btih:' + 'A'.repeat(32)).hash, 'A'.repeat(32))
  assert.throws(() => inspectMagnet(link + '&dn=' + '山'.repeat(6000)))
})

test('collapse folders and filter sample by name or type', () => {
  assert.equal(rows(sample.files, '', new Set(['视频/']), 'all').filter((r) => r.entry).length, 4)
  assert.equal(rows(sample.files, '蓝调', new Set(), 'photo')[1].name, '蓝调时刻.jpg')
  assert.equal(rows(sample.files, '', new Set(), 'video').length, 4)
})
