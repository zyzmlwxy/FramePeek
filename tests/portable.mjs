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
  const channels = new Map()
  let nextChannel = 0
  window.__TAURI_INTERNALS__ = {
    transformCallback(fn) {
      channels.set(++nextChannel, fn)
      return nextChannel
    },
    unregisterCallback(id) {
      channels.delete(id)
    },
    invoke(command, args) {
      if (command === 'download_update') {
        const { onProgress, ...params } = args
        const send = channels.get(onProgress.id)
        let index = 0
        window.calls.push({ command, ...params })
        return new Promise((finish, reject) => {
          window.download = {
            finish, reject,
            progress: (message) => send({ index: index++, message }),
          }
        }).finally(() => send({ index, end: true }))
      }
      window.calls.push({ command, ...args })
      if (command === 'cancel_update') return Promise.resolve()
      if (command === 'check_update' || command === 'install_update') {
        return new Promise((finish, reject) => {
          window.update = { finish, reject }
        })
      }
      if (command === 'lookup_online') {
        return new Promise((finish, reject) => {
          window.lookup = { finish, reject }
        })
      }
      if (command === 'load_screenshot') {
        return new Promise((finish, reject) => {
          window.shot = { finish, reject }
        })
      }
      // Keep the pending promise so a test can deliver a late response after cancellation.
      if (command === 'cancel_magnet' || command === 'cancel_screenshot') return Promise.resolve()
      throw new Error('意外的客户端命令 ' + command)
    },
  }
}

const button = (page, name) => page.getByRole('button', { name, exact: true })
const input = (page) => page.getByLabel('磁力链接', { exact: true })
const panel = (page) => page.getByLabel('在线解析', { exact: true })
const gallery = (page) => page.getByLabel('截图预览', { exact: true })
const calls = (page) => page.evaluate(() => window.calls)
const storage = (page) => page.evaluate(() => [Object.entries(localStorage), Object.entries(sessionStorage)])

async function submit(page, value = magnet) {
  await input(page).fill(value)
  await button(page, '查询').click()
}

async function showSummary(page, screenshotCount = 3, externalScreenshots) {
  await submit(page)
  await page.evaluate((shots) => window.lookup.finish({
    name: '合成测试视频', size: 1048576, count: 1, fileType: 'video', ...shots,
  }), { screenshotCount, externalScreenshots })
  await gallery(page).waitFor()
  return (await calls(page)).findLast((call) => call.command === 'lookup_online').id
}

// Use two distinct, decodable PNGs so a late reply cannot pass as the current image.
const png = (page, color) => page.evaluate((color) => {
  const canvas = document.createElement('canvas')
  canvas.width = 16
  canvas.height = 9
  const ctx = canvas.getContext('2d')
  ctx.fillStyle = color
  ctx.fillRect(0, 0, canvas.width, canvas.height)
  return canvas.toDataURL()
}, color)

async function checkImage(container, name, src) {
  const image = container.getByRole('img', { name, exact: true })
  await image.waitFor()
  await image.evaluate((el) => el.decode())
  assert.equal(await image.getAttribute('src'), src)
}

test('外站首图自动询问，确认后直接预览，授权仅对本次查询有效', async (t) => {
  const page = await openPage(t, phone, mockNative)
  const saved = await storage(page)
  const queryId = await showSummary(page, 3, [0, 2])
  const consent = page.getByRole('dialog', { name: '允许加载外站截图' })
  await consent.waitFor()
  assert.match(await consent.innerText(), /whatslink\.link.*IP 和图片路径/)
  assert.deepEqual(await calls(page), [{ command: 'lookup_online', hash, id: queryId }])
  await button(page, '允许并加载').click()
  const data = await png(page, 'navy')
  for (const index of [0, 1, 2]) {
    const name = '截图 ' + (index + 1)
    if (index !== 0) await button(page, name).click()
    assert.deepEqual((await calls(page)).at(-1), {
      command: 'load_screenshot', queryId, index, id: index + 1,
      ...(index === 1 ? {} : { allowExternal: true }),
    })
    await page.evaluate((src) => window.shot.finish(src), data)
    await checkImage(gallery(page), name, data)
    assert.equal((await calls(page)).length, index + 2)
  }
  await button(page, '清除结果').click()
  const nextId = await showSummary(page, 3, [0, 2])
  await consent.waitFor()
  const before = await calls(page)
  assert.deepEqual(before.at(-1), { command: 'lookup_online', hash, id: nextId })
  await button(page, '取消').click()
  assert.match(await panel(page).innerText(), /合成测试视频/)
  assert.equal(await gallery(page).locator('img').count(), 0)
  assert.deepEqual(await calls(page), before)
  await button(page, '截图 1').click()
  await consent.waitFor()
  await page.keyboard.press('Escape')
  await consent.waitFor({ state: 'hidden' })
  assert.deepEqual(await calls(page), before)
  assert.deepEqual(await storage(page), saved)
})

test('混合来源仅自动加载同站首图，选择外站图时才询问', async (t) => {
  const page = await openPage(t, desktop, mockNative)
  const queryId = await showSummary(page, 2, [1])
  const data = await png(page, 'teal')
  await page.evaluate((src) => window.shot.finish(src), data)
  await checkImage(gallery(page), '截图 1', data)
  await button(page, '截图 2').click()
  await button(page, '取消').click()
  await checkImage(gallery(page), '截图 1', data)
  assert.deepEqual(await calls(page), [
    { command: 'lookup_online', hash, id: queryId },
    { command: 'load_screenshot', queryId, index: 0, id: 1 },
  ])
})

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
    assert.equal(await gallery(page).count(), 0)
    await button(page, '设置').click()
    assert.equal(await button(page, '检查更新').count(), 0)
    assert.equal(await button(page, '检查测试版').count(), 0)
    await button(page, '完成').click()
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
      screenshotCount: 0, screenshots: [{ screenshot: 'https://example.invalid/ignored' }],
    }), name)
    const result = panel(page)
    await result.getByRole('heading', { name: '在线摘要' }).waitFor()
    assert.match(await result.innerText(), /whatslink\.info/)
    assert.match(await result.innerText(), /未经校验/)
    assert.ok((await result.textContent()).includes(name))
    assert.deepEqual(await result.locator('dd').allInnerTexts(), ['1 GB', '1 个', '文件夹'])
    assert.match(await result.innerText(), /暂无可用截图/)
    assert.equal(await gallery(page).count(), 0)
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

  test(`查询后自动预览首图，支持放大和收起，清除后不留存（${device}）`, async (t) => {
    const page = await openPage(t, viewport, mockNative)
    const saved = await storage(page)
    const queryId = await showSummary(page)
    const preview = gallery(page)
    assert.equal(await preview.getByRole('button', { name: /^截图 \d+$/ }).count(), 3)
    assert.doesNotMatch(await preview.innerText(), /\d+:\d+:\d+/)
    assert.equal(await preview.locator('img').count(), 0)
    await button(page, '取消加载').waitFor()
    assert.equal(await button(page, '截图 1').getAttribute('aria-pressed'), 'true')
    assert.deepEqual(await calls(page), [
      { command: 'lookup_online', hash, id: queryId },
      { command: 'load_screenshot', queryId, index: 0, id: 1 },
    ])
    const data = await png(page, 'teal')
    await page.evaluate((src) => window.shot.finish(src), data)
    await checkImage(preview, '截图 1', data)
    assert.equal((await calls(page)).length, 2)
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))

    await button(page, '放大截图').click()
    const viewer = page.getByRole('dialog', { name: '查看大图' })
    await checkImage(viewer, '截图 1', data)
    assert.ok(await viewer.evaluate((el) => el.scrollWidth <= el.clientWidth))
    if (viewport === phone) await button(page, '关闭大图').click()
    else await page.keyboard.press('Escape')
    await viewer.waitFor({ state: 'hidden' })
    await button(page, '收起截图').click()
    await preview.locator('img').waitFor({ state: 'hidden' })
    await button(page, '截图 1').click()
    await checkImage(preview, '截图 1', data)
    assert.equal((await calls(page)).length, 2)
    assert.deepEqual(await storage(page), saved)

    await button(page, '清除结果').click()
    assert.equal(await preview.count(), 0)
    assert.equal((await page.content()).includes(data), false)
    assert.deepEqual((await calls(page)).at(-1), { command: 'cancel_magnet', id: queryId })
    assert.deepEqual(await storage(page), saved)
    const nextId = await showSummary(page)
    assert.notEqual(nextId, queryId)
    assert.deepEqual((await calls(page)).at(-1), {
      command: 'load_screenshot', queryId: nextId, index: 0, id: 1,
    })
    assert.equal(await preview.locator('img').count(), 0)
  })
}

test('自动预览可取消，清除查询后迟到的首图不能恢复', async (t) => {
  const page = await openPage(t, phone, mockNative)
  const data = await png(page, 'orange')
  const queryId = await showSummary(page, 1)
  await button(page, '取消加载').click()
  await page.evaluate((src) => window.shot.finish(src), data)
  assert.equal(await gallery(page).locator('img').count(), 0)
  assert.deepEqual(await calls(page), [
    { command: 'lookup_online', hash, id: queryId },
    { command: 'load_screenshot', queryId, index: 0, id: 1 },
    { command: 'cancel_screenshot', queryId, id: 1 },
  ])

  const nextId = await showSummary(page)
  assert.deepEqual((await calls(page)).at(-1), {
    command: 'load_screenshot', queryId: nextId, index: 0, id: 1,
  })
  await button(page, '清除结果').click()
  assert.deepEqual((await calls(page)).at(-1), { command: 'cancel_magnet', id: nextId })
  await page.evaluate((src) => window.shot.finish(src), data)
  await page.locator('canvas').waitFor()
  assert.equal(await panel(page).count(), 0)
  assert.equal((await page.content()).includes(data), false)
})

test('只保留最近查看的三张截图，重新访问会更新缓存顺序', async (t) => {
  const page = await openPage(t, phone, mockNative)
  await showSummary(page, 12)
  const preview = gallery(page)
  const data = await png(page, 'navy')
  await page.evaluate((src) => window.shot.finish(src), data)
  await checkImage(preview, '截图 1', data)
  assert.equal((await calls(page)).length, 2)
  for (const [n, cached] of [[2, false], [3, false], [1, true], [12, false], [1, true], [2, false]]) {
    const before = (await calls(page)).length
    await button(page, '截图 ' + n).click()
    assert.equal((await calls(page)).length, before + (cached ? 0 : 1))
    if (!cached) await page.evaluate((src) => window.shot.finish(src), data)
    await checkImage(preview, '截图 ' + n, data)
  }
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
})

test('切换和取消截图请求时忽略旧结果，失败后仅手动重试', async (t) => {
  const page = await openPage(t, phone, mockNative)
  const queryId = await showSummary(page)
  const preview = gallery(page)
  const first = await png(page, 'orange')
  const second = await png(page, 'teal')
  await page.evaluate(() => { window.finishFirst = window.shot.finish })
  await button(page, '截图 2').click()
  await page.evaluate((src) => window.shot.finish(src), second)
  await checkImage(preview, '截图 2', second)
  await page.evaluate((src) => window.finishFirst(src), first)
  await checkImage(preview, '截图 2', second)

  await button(page, '截图 3').click()
  await button(page, '取消加载').click()
  await page.evaluate((src) => window.shot.finish(src), first)
  assert.equal(await preview.locator('img').count(), 0)
  await button(page, '截图 3').click()
  await page.evaluate(() => window.shot.reject('获取失败'))
  await preview.getByRole('alert').waitFor()
  assert.equal((await calls(page)).length, 7)
  await button(page, '重试加载').click()
  await page.evaluate((src) => window.shot.finish(src), first)
  await checkImage(preview, '截图 3', first)

  const history = (await calls(page)).slice(1)
  const ids = history.filter((call) => call.command === 'load_screenshot').map((call) => call.id)
  assert.equal(new Set(ids).size, 5)
  const load = (id, index) => ({ command: 'load_screenshot', queryId, index, id })
  const cancel = (id) => ({ command: 'cancel_screenshot', queryId, id })
  assert.deepEqual(history, [
    load(ids[0], 0), cancel(ids[0]), load(ids[1], 1), load(ids[2], 2),
    cancel(ids[2]), load(ids[3], 2), load(ids[4], 2),
  ])
})

test('拒绝外部图片地址、SVG 和损坏的 PNG，截图异常不影响摘要', async (t) => {
  const page = await openPage(t, phone, mockNative)
  await showSummary(page)
  const preview = gallery(page)
  const invalid = ['https://example.invalid/image.png', 'data:image/svg+xml;base64,PHN2Zy8+', 'data:image/png;base64,YWJj']
  for (const [index, src] of invalid.entries()) {
    if (index > 0) await button(page, '重试加载').click()
    await page.evaluate((src) => window.shot.finish(src), src)
    await preview.getByRole('alert').waitFor()
    assert.equal((await calls(page)).length, index + 2)
    assert.equal(await preview.locator('img, iframe, a').count(), 0)
    assert.match(await panel(page).innerText(), /合成测试视频/)
  }
})

test('新查询使上次截图失效，异常数量不生成截图入口', async (t) => {
  const page = await openPage(t, desktop, mockNative)
  const previous = await showSummary(page)
  await submit(page)
  await page.evaluate(() => window.lookup.finish({
    name: '下一个摘要', size: 1, count: 1, fileType: 'image', screenshotCount: 13,
  }))
  await panel(page).getByText('下一个摘要').waitFor()
  await page.evaluate((src) => window.shot.finish(src), await png(page, 'orange'))
  assert.equal(await gallery(page).count(), 0)
  assert.equal(await panel(page).locator('img').count(), 0)
  assert.match(await panel(page).innerText(), /暂无可用截图/)
  assert.ok((await calls(page)).some((call) => call.command === 'cancel_magnet' && call.id === previous))
  assert.equal((await calls(page)).filter((call) => call.command === 'load_screenshot').length, 1)
})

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
    name: '过期的结果', count: 1, size: 42, fileType: 'video', screenshotCount: 2,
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

test('明确区分服务没有截图、地址被拦截和截图格式异常', async (t) => {
  const page = await openPage(t, phone, mockNative)
  for (const [screenshotIssue, text] of [
    ['none', 'Whatslink 未提供这条资源的截图'],
    ['blocked', '截图地址不在允许范围内，已拦截'],
    ['invalid', 'Whatslink 返回的截图信息格式异常'],
  ]) {
    await submit(page)
    await page.evaluate((screenshotIssue) => window.lookup.finish({
      name: '合成测试', size: 42, count: 1, fileType: 'folder', screenshotCount: 0, screenshotIssue,
    }), screenshotIssue)
    await panel(page).getByText(text).waitFor()
    assert.equal(await gallery(page).count(), 0)
  }
  assert.deepEqual((await calls(page)).map((c) => c.command), Array(3).fill('lookup_online'))
})

const available = { status: 'available', platform: 'android', version: '1.2.3', size: 4 * 1024 * 1024 }

test('只手动检查更新，区分未发布、已最新、缺少安装包和网络失败', async (t) => {
  const page = await openPage(t, phone, mockNative)
  const saved = await storage(page)
  await input(page).fill(magnet)
  await button(page, '设置').click()
  const dialog = page.getByRole('dialog')
  assert.match(await dialog.innerText(), /当前版本 v\d+\.\d+\.\d+/)
  assert.match(await dialog.innerText(), /GitHub/)
  assert.deepEqual(await calls(page), [])
  const expected = []
  for (const [status, channel, text] of [
    ['unpublished', 'stable', '暂无正式发布'],
    ['current', 'stable', '已是最新版本'],
    ['missing', 'stable', '新版本尚未提供适用于本设备的安装包'],
    ['unpublished', 'beta', '暂无测试版'],
    ['current', 'beta', '没有比当前版本更新的测试版'],
    ['missing', 'beta', '新测试版尚未提供适用于本设备的安装包'],
  ]) {
    await button(page, channel === 'beta' ? '检查测试版' : '检查更新').click()
    expected.push({ command: 'check_update', channel, id: expected.length + 1 })
    await page.evaluate((status) => window.update.finish({ status }), status)
    await dialog.getByText(text).waitFor()
    assert.equal(await button(page, '下载更新').count(), 0)
    assert.equal(await button(page, '下载测试版').count(), 0)
  }
  await button(page, '检查更新').click()
  expected.push({ command: 'check_update', channel: 'stable', id: expected.length + 1 })
  await page.evaluate(() => window.update.reject('无法连接 GitHub'))
  await dialog.getByRole('alert').filter({ hasText: '无法连接 GitHub' }).waitFor()
  assert.deepEqual(await calls(page), expected)
  assert.deepEqual(await storage(page), saved)
})

test('升级后再次检查显示当前测试版本号，不能重复安装', async (t) => {
  const page = await openPage(t, phone, mockNative)
  await button(page, '设置').click()
  const dialog = page.getByRole('dialog')
  const version = (await dialog.innerText()).match(/当前版本 v([0-9.]+)/)[1]
  await button(page, '检查测试版').click()
  await page.evaluate((version) => window.update.finish({ status: 'current', version }), version)
  await dialog.getByText('已是最新测试版 v' + version + '。').waitFor()
  assert.equal(await button(page, '下载测试版').count(), 0)
  assert.equal(await button(page, '安装测试版').count(), 0)
  assert.equal((await calls(page)).length, 1)
})

for (const [platform, channel] of [
  ['android', 'stable'], ['android', 'beta'], ['windows', 'stable'], ['windows', 'beta'],
]) {
  const beta = channel === 'beta'
  const label = beta ? '测试版' : '正式版'
  const viewport = platform === 'android' ? { width: 320, height: 480 } : desktop
  test(`${platform} ${label}需主动下载并安装，关闭设置后保留进度和校验状态`, async (t) => {
    const page = await openPage(t, viewport, mockNative)
    await button(page, '设置').click()
    const dialog = page.getByRole('dialog')
    await button(page, beta ? '检查测试版' : '检查更新').click()
    await page.evaluate((data) => window.update.finish(data), { ...available, platform })
    await dialog.getByText(label + ' v1.2.3').waitFor()
    assert.match(await dialog.innerText(), /4 MB/)
    if (beta) {
      assert.match(await dialog.innerText(), /测试版可能不稳定/)
      if (platform === 'android') assert.match(await dialog.innerText(), /签名一致/)
    }
    assert.ok(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth))
    assert.equal((await calls(page)).length, 1)

    await button(page, beta ? '下载测试版' : '下载更新').click()
    assert.equal(await button(page, '检查更新').count(), 0)
    assert.equal(await button(page, '检查测试版').count(), 0)
    await page.evaluate(() => window.download.progress(1024 * 1024))
    const progress = dialog.getByRole('progressbar', { name: '下载进度' })
    assert.equal(await progress.getAttribute('aria-valuenow'), '25')
    await button(page, '完成').click()
    await button(page, '使用说明').click()
    await button(page, '关闭').click()
    await button(page, '设置').click()
    assert.equal(await progress.getAttribute('aria-valuenow'), '25')
    await page.evaluate(() => window.download.progress(4 * 1024 * 1024))
    await dialog.getByText('正在校验…').waitFor()
    const install = button(page, platform === 'android'
      ? (beta ? '安装测试版' : '安装更新')
      : (beta ? '安装测试版并重启' : '安装并重启'))
    assert.equal(await install.count(), 0)
    await page.evaluate(() => window.download.finish())
    await install.waitFor()
    assert.match(await dialog.innerText(), /安装包已校验/)
    assert.ok(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth && el.clientHeight <= innerHeight))
    assert.deepEqual(await calls(page), [
      { command: 'check_update', channel, id: 1 },
      { command: 'download_update', channel, version: '1.2.3', id: 2 },
    ])

    if (platform === 'android') {
      await install.click()
      await page.evaluate(() => window.update.finish('permission'))
      await dialog.getByText('允许帧览安装应用').waitFor()
      await button(page, '完成').click()
      await button(page, '设置').click()
      await install.click()
      await page.evaluate(() => window.update.finish('installer'))
      await dialog.getByText('请在系统安装界面确认').waitFor()
    } else {
      assert.match(await dialog.innerText(), /关闭当前窗口/)
      await install.click()
      await page.evaluate(() => window.update.finish('restarting'))
      await dialog.getByText('正在重启帧览').waitFor()
    }
    assert.deepEqual((await calls(page)).at(-1), { command: 'install_update', channel, version: '1.2.3' })
  })
}

test('切换渠道时即使版本号相同也不能安装上一渠道已下载的包', async (t) => {
  const page = await openPage(t, phone, mockNative)
  await button(page, '设置').click()
  await button(page, '检查测试版').click()
  await page.evaluate((data) => window.update.finish(data), available)
  await button(page, '下载测试版').click()
  await page.evaluate(() => window.download.finish())
  await button(page, '安装测试版').waitFor()

  await button(page, '检查更新').click()
  assert.equal(await button(page, '安装测试版').count(), 0)
  await page.evaluate((data) => window.update.finish(data), available)
  await button(page, '下载更新').waitFor()
  assert.equal(await button(page, '安装更新').count(), 0)
  await button(page, '下载更新').click()
  await page.evaluate(() => window.download.finish())
  await button(page, '安装更新').click()
  assert.deepEqual((await calls(page)).map(({ command, channel }) => [command, channel]), [
    ['check_update', 'beta'], ['download_update', 'beta'],
    ['check_update', 'stable'], ['download_update', 'stable'], ['install_update', 'stable'],
  ])
})

test('跨渠道取消后不接受迟到结果，校验失败不能安装', async (t) => {
  const page = await openPage(t, phone, mockNative)
  await button(page, '设置').click()
  await button(page, '检查测试版').click()
  await page.evaluate(() => { window.cancelled = window.update })
  await button(page, '取消检查').click()
  await button(page, '检查更新').click()
  await page.evaluate((data) => window.cancelled.finish(data), available)
  await button(page, '取消检查').waitFor()
  await page.evaluate((data) => window.update.finish(data), available)

  await button(page, '下载更新').click()
  await page.evaluate(() => { window.late = window.download })
  await button(page, '取消下载').click()
  await button(page, '检查测试版').click()
  await page.evaluate((data) => window.update.finish(data), available)
  await button(page, '下载测试版').click()
  await page.evaluate(() => {
    window.late.progress(4 * 1024 * 1024)
    window.late.finish()
  })
  assert.equal(await page.getByRole('progressbar').getAttribute('aria-valuenow'), '0')
  await page.evaluate(() => window.download.reject('安装包校验失败'))
  await page.getByRole('alert').waitFor()
  assert.equal(await button(page, '安装更新').count(), 0)
  assert.equal(await button(page, '安装测试版').count(), 0)
  assert.equal(await button(page, '下载测试版').count(), 1)
  const [check, cancelCheck, , first, cancelFirst, , retry] = await calls(page)
  assert.deepEqual(cancelCheck, { command: 'cancel_update', id: check.id })
  assert.deepEqual(cancelFirst, { command: 'cancel_update', id: first.id })
  assert.notEqual(first.id, retry.id)
  assert.equal(first.channel, 'stable')
  assert.equal(retry.channel, 'beta')
})
