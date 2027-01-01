import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { copyFile, mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import test, { after, before } from 'node:test'
import { pathToFileURL } from 'node:url'
import { chromium } from 'playwright-core'

const hash = 'ab'.repeat(20)
const magnet = 'magnet:?xt=urn:btih:' + hash + '&dn=offline&tr=https%3A%2F%2Ftracker.invalid%2Fprivate&x.pe=127.0.0.1:1234'
const phone = { width: 360, height: 800 }
const desktop = { width: 1230, height: 830 }
const directory = await mkdtemp(join(tmpdir(), 'framepeek-'))
const html = pathToFileURL(join(directory, 'FramePeek.html'))
let browser

before(async () => {
  // Only the HTML is distributed. Its original neighbors must not be required.
  await copyFile(new URL('../portable/index.html', import.meta.url), html)
  const executablePath = process.env.CHROME_PATH || process.env.PATH.split(delimiter)
    .flatMap((dir) => ['google-chrome', 'chromium'].map((name) => join(dir, name)))
    .find(existsSync)
  browser = await chromium.launch(executablePath || process.platform === 'linux'
    ? { executablePath }
    : { channel: 'chrome' })
})

after(async () => {
  await browser?.close()
  await rm(directory, { recursive: true })
})

async function openPage(t, viewport, init) {
  const page = await browser.newPage({ viewport, offline: true })
  page.setDefaultTimeout(10_000)
  const problems = []
  page.on('pageerror', (e) => problems.push(e.message))
  page.on('request', (request) => {
    if (request.url() !== html.href) problems.push(request.url())
  })
  t.after(async () => {
    await page.close()
    assert.deepEqual(problems, [])
  })
  if (init) await page.addInitScript(init)
  await page.goto(html.href)
  await page.locator('canvas').waitFor()
  return page
}

function mockNative() {
  // Simulate an upgrade from a version with BT selected and direct retries enabled.
  localStorage.setItem('magnetMode', 'bt')
  localStorage.setItem('fallbackPeers', 'true')
  window.isTauri = true
  window.calls = []
  window.__TAURI_INTERNALS__ = {
    invoke(command, args) {
      window.calls.push({ command, ...args })
      if (command === 'lookup_online') {
        return new Promise((finish, reject) => {
          window.lookup = { finish, reject }
        })
      }
      // Keep the pending promise so a test can deliver a late response after cancellation.
      if (command === 'cancel_magnet') return Promise.resolve()
      throw new Error('意外的客户端命令 ' + command)
    },
  }
}

const button = (page, name) => page.getByRole('button', { name, exact: true })
const input = (page) => page.getByLabel('磁力链接', { exact: true })
const panel = (page) => page.getByLabel('在线解析', { exact: true })
const calls = (page) => page.evaluate(() => window.calls)
const storage = (page) => page.evaluate(() => [Object.entries(localStorage), Object.entries(sessionStorage)])

async function submit(page, value = magnet) {
  await input(page).fill(value)
  await button(page, '查询').click()
}

async function checkNoFileImport(page) {
  assert.equal(await page.locator('input[type=file]').count(), 0)
  assert.equal(await page.getByRole('button', { name: /种子|torrent|BT 获取目录/ }).count(), 0)
  const result = await page.evaluate(() => {
    const file = new File(['local test data'], 'drop.torrent', { type: 'application/x-bittorrent' })
    let reads = 0
    for (const method of ['arrayBuffer', 'text', 'stream', 'slice']) {
      file[method] = () => { reads++; throw new Error('不应读取拖入的文件') }
    }
    const dataTransfer = new DataTransfer()
    dataTransfer.items.add(file)
    const event = new DragEvent('drop', { dataTransfer, bubbles: true, cancelable: true })
    document.querySelector('canvas').dispatchEvent(event)
    return { prevented: event.defaultPrevented, reads }
  })
  assert.deepEqual(result, { prevented: true, reads: 0 })
}

for (const [device, viewport] of [['桌面', desktop], ['手机', phone]]) {
  test(`离线 HTML 仅运行示例，支持时间轴、搜索和筛选（${device}）`, async (t) => {
    const page = await openPage(t, viewport)
    const list = await page.getByLabel('文件列表').boundingBox()
    const view = await page.getByLabel('文件预览').boundingBox()
    assert.ok(viewport === phone ? view.y + view.height <= list.y : list.x + list.width <= view.x)
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    assert.equal(await input(page).count(), 0)
    assert.equal(await button(page, '查询').count(), 0)
    await checkNoFileImport(page)
    await button(page, '50%').click()
    assert.equal(await page.locator('.timecode').innerText(), '00:05:00')
    await page.getByLabel('按类型筛选').selectOption('photo')
    await page.getByLabel('搜索文件').fill('蓝调')
    assert.deepEqual(await page.locator('.filename').allInnerTexts(), ['照片', '蓝调时刻.jpg'])
    await page.getByRole('button', { name: /蓝调时刻/ }).click()
    await page.getByLabel('文件预览').getByRole('heading', { name: '蓝调时刻.jpg' }).waitFor()
  })

  test(`旧版 BT 设置不会启用旧命令，拖入文件不读取（${device}）`, async (t) => {
    const page = await openPage(t, viewport, mockNative)
    await checkNoFileImport(page)
    await button(page, '设置').click()
    const dialog = page.getByRole('dialog')
    assert.doesNotMatch(await dialog.innerText(), /直连|磁力解析方式|BT 节点/)
    assert.ok(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth))
    await button(page, '完成').click()
    await input(page).fill(magnet)
    assert.deepEqual(await calls(page), [])
    await button(page, '查询').click()
    const [first] = await calls(page)
    assert.ok(Number.isInteger(first.id))
    assert.deepEqual(await calls(page), [{ command: 'lookup_online', hash, id: first.id }])
    await button(page, '查看示例').click()
    assert.deepEqual(await calls(page), [first, { command: 'cancel_magnet', id: first.id }])
    await page.evaluate(() => window.lookup.finish({ name: '已过期', size: 32, count: 1, fileType: 'text' }))
    assert.equal(await panel(page).count(), 0)
    await page.locator('canvas').waitFor()
  })

  test(`在线摘要只展示纯文本，清除后不留存查询结果（${device}）`, async (t) => {
    const page = await openPage(t, viewport, mockNative)
    const saved = await storage(page)
    const note = await page.locator('.source-note').innerText()
    assert.match(note, /whatslink\.info/)
    assert.match(note, /IP/)
    assert.match(note, /标识/)
    await submit(page)
    const name = '<img src="https://example.invalid/image">' + 'x'.repeat(90)
    await page.evaluate((name) => window.lookup.finish({
      name, size: 1073741824, count: 1, fileType: 'folder',
      screenshots: [{ screenshot: 'https://example.invalid/ignored' }],
    }), name)
    const result = panel(page)
    await result.getByRole('heading', { name: '在线摘要' }).waitFor()
    assert.match(await result.innerText(), /whatslink\.info/)
    assert.match(await result.innerText(), /未经校验/)
    assert.ok((await result.textContent()).includes(name))
    assert.deepEqual(await result.locator('dd').allInnerTexts(), ['1 GB', '1 个', '文件夹'])
    assert.equal(await result.locator('img, video, canvas, iframe, a').count(), 0)
    assert.equal(await page.getByLabel('文件列表').count(), 0)
    assert.equal(await page.getByRole('button', { name: /种子|torrent|BT 获取目录/ }).count(), 0)
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    assert.deepEqual(await storage(page), saved)
    await button(page, '清除结果').click()
    assert.equal(await result.count(), 0)
    assert.equal(await input(page).inputValue(), '')
    assert.equal((await page.locator('body').textContent()).includes(name), false)
    assert.deepEqual(await storage(page), saved)
    assert.equal((await calls(page)).length, 1)
  })
}

test('阻止外部网址和纯 v2 链接进入查询命令', async (t) => {
  const page = await openPage(t, phone, mockNative)
  for (const value of ['https://example.invalid/', 'magnet:?xt=urn:btmh:1220' + 'c'.repeat(64)]) {
    await submit(page, value)
    await page.getByRole('alert').waitFor()
    assert.deepEqual(await calls(page), [])
  }
})

test('在线查询需主动重试，取消后旧结果不能覆盖新摘要', async (t) => {
  const page = await openPage(t, phone, mockNative)
  const result = panel(page)
  const saved = await storage(page)
  await submit(page)
  await page.evaluate(() => window.lookup.reject('在线服务暂不可用'))
  await result.getByRole('alert').filter({ hasText: '在线服务暂不可用' }).waitFor()
  assert.equal((await calls(page)).length, 1)
  await button(page, '重试').click()
  await page.evaluate(() => { window.finishLate = window.lookup.finish })
  await button(page, '取消查询').click()
  await result.getByRole('heading', { name: '已取消查询' }).waitFor()
  await button(page, '重试').click()
  await page.evaluate(() => window.lookup.finish({
    name: '多文件合集', count: 12, size: null, fileType: 'unknown',
  }))
  await result.getByRole('heading', { name: '在线摘要' }).waitFor()
  await page.evaluate(() => window.finishLate({
    name: '过期的结果', count: 1, size: 42, fileType: 'text',
  }))
  assert.deepEqual(await result.locator('dd').allInnerTexts(), ['未知', '12 个', '未知'])
  assert.match(await result.innerText(), /多文件合集/)
  assert.equal(await page.getByLabel('文件列表').count(), 0)
  assert.deepEqual(await storage(page), saved)
  const history = await calls(page)
  const [first, second, , third] = history
  assert.equal(new Set([first.id, second.id, third.id]).size, 3)
  const online = (id) => ({ command: 'lookup_online', hash, id })
  assert.deepEqual(history, [
    online(first.id), online(second.id), { command: 'cancel_magnet', id: second.id }, online(third.id),
  ])
})
