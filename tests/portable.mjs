import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { copyFile, mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import test, { after, before } from 'node:test'
import { pathToFileURL } from 'node:url'
import { chromium } from 'playwright-core'

const info = 'd6:lengthi42e4:name7:one.mp4e'
const magnet = 'magnet:?xt=urn:btih:' + 'ab'.repeat(20) + '&dn=offline'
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
  if (init) await page.addInitScript(init, info)
  await page.goto(html.href)
  await page.locator('canvas').waitFor()
  return page
}

for (const mobile of [false, true]) {
  test(`单文件离线启动、示例时间轴和本地目录（${mobile ? '手机' : '桌面'}）`, async (t) => {
    const viewport = mobile ? { width: 360, height: 800 } : { width: 1230, height: 830 }
    const page = await openPage(t, viewport)
    const list = await page.getByLabel('文件列表').boundingBox()
    const view = await page.getByLabel('文件预览').boundingBox()
    assert.ok(mobile ? view.y + view.height <= list.y : list.x + list.width <= view.x)
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    await page.getByRole('button', { name: '50%', exact: true }).click()
    assert.equal(await page.locator('.timecode').innerText(), '00:05:00')

    await page.getByLabel('磁力链接').fill(magnet)
    await page.getByRole('button', { name: /^解析/ }).click()
    await page.getByText('网页版不连接 BT 网络').waitFor()
    await page.getByRole('button', { name: '设置', exact: true }).click()
    assert.equal(await page.getByRole('checkbox').count(), 0)
    assert.equal(await page.getByLabel('磁力解析方式').count(), 0)
    await page.getByRole('button', { name: '完成' }).click()
    await page.locator('input[type=file]').setInputFiles({
      name: 'local.torrent',
      mimeType: 'application/x-bittorrent',
      buffer: Buffer.from(`d4:info${info}e`),
    })
    const file = page.getByRole('button', { name: /one\.mp4/ })
    await file.waitFor()
    assert.equal(await page.getByLabel('目录概览').isVisible(), !mobile)
    await file.click()
    await page.getByText('未下载文件内容').waitFor()
    assert.equal(await page.locator('canvas').isVisible(), false)
  })
}

function mockNative(metadata) {
  window.isTauri = true
  window.calls = []
  window.__TAURI_INTERNALS__ = {
    transformCallback: () => 1,
    async invoke(command, args) {
      if (command === 'supports_peer_fallback') return true
      const { progress, ...request } = args
      window.calls.push({ command, ...request })
      if (command === 'cancel_magnet') return window.lookup.reject('已取消解析')
      if (command === 'lookup_online') {
        return new Promise((finish, reject) => {
          window.lookup = { finish, reject }
        })
      }
      if (command !== 'resolve_magnet') throw new Error(command)
      return new Promise((resolve, reject) => {
        window.lookup = {
          reject,
          finish: () => resolve(new TextEncoder().encode(metadata).buffer),
          report: (direct, update = {}) => progress.onmessage({
            phase: 'metadata', peers: 1, received: 1, total: 2, direct, ...update,
          }),
        }
      })
    },
  }
}

const storage = (page) => page.evaluate(() => [Object.entries(localStorage), Object.entries(sessionStorage)])

for (const mobile of [false, true]) {
  test(`模拟 ${mobile ? '手机' : '桌面'} IPC，默认只查在线摘要，手动选择 BT 才获取目录`, async (t) => {
    const viewport = mobile ? { width: 360, height: 800 } : { width: 1230, height: 830 }
    const page = await openPage(t, viewport, mockNative)
    const panel = page.getByLabel('在线解析', { exact: true })
    const link = magnet + '&tr=https%3A%2F%2Ftracker.invalid%2Fprivate&x.pe=127.0.0.1:1234'
    const saved = await storage(page)
    assert.match(await page.locator('.source-note').innerText(), /whatslink\.info.*资源标识.*IP/)
    await page.getByLabel('磁力链接', { exact: true }).fill(link)
    assert.deepEqual(await page.evaluate(() => window.calls), [])
    await page.getByRole('button', { name: /^解析/ }).click()
    const [first] = await page.evaluate(() => window.calls)
    assert.ok(Number.isInteger(first.id))
    assert.deepEqual(first, { command: 'lookup_online', hash: 'ab'.repeat(20), id: first.id })

    // Even one reported file in a folder does not give us a filename or file tree.
    const name = '<img src="https://example.invalid/image">' + 'x'.repeat(90)
    await page.evaluate((name) => window.lookup.finish({
      name, size: 1073741824, count: 1, fileType: 'folder',
    }), name)
    await panel.getByRole('heading', { name: '在线摘要' }).waitFor()
    assert.match(await panel.innerText(), /whatslink\.info/)
    assert.match(await panel.innerText(), /未校验/)
    assert.ok((await panel.textContent()).includes(name))
    assert.deepEqual(await panel.locator('dd').allInnerTexts(), ['1 GB', '1 个', '文件夹'])
    assert.equal(await panel.locator('img, video, canvas').count(), 0)
    assert.equal(await page.getByLabel('文件列表').count(), 0)
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    assert.deepEqual(await storage(page), saved)
    assert.deepEqual(await page.evaluate(() => window.calls), [first])

    await panel.getByRole('button', { name: '通过 BT 获取目录' }).click()
    const [, second] = await page.evaluate(() => window.calls)
    assert.notEqual(first.id, second.id)
    assert.deepEqual(second, { command: 'resolve_magnet', id: second.id, link, fallbackPeers: false })
    // Neither cancelling nor failing the manual lookup should cost another API call.
    if (mobile) await page.getByRole('button', { name: '取消解析' }).click()
    else await page.evaluate(() => window.lookup.reject('未找到候选地址'))
    await page.getByRole('button', { name: '返回在线摘要' }).click()
    await panel.getByRole('heading', { name: '在线摘要' }).waitFor()
    assert.ok((await panel.textContent()).includes(name))
    assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === 'lookup_online').length), 1)
    await panel.getByRole('button', { name: '通过 BT 获取目录' }).click()
    await page.evaluate(() => window.lookup.finish())
    await page.getByRole('button', { name: /one\.mp4/ }).waitFor()
    assert.equal(await panel.count(), 0)
    assert.deepEqual(await storage(page), saved)
  })

  test(`模拟 ${mobile ? 'Android' : 'Windows'} IPC，失败后直连设置刷新后保留，只影响后续请求`, async (t) => {
    const viewport = mobile ? { width: 360, height: 800 } : { width: 1230, height: 830 }
    const page = await openPage(t, viewport, mockNative)
    const settings = page.getByRole('button', { name: '设置', exact: true })
    const fallback = page.getByRole('checkbox', { name: '失败后尝试直连' })
    const done = page.getByRole('button', { name: '完成' })
    const submit = page.getByRole('button', { name: /^解析/ })
    const cancel = page.getByRole('button', { name: '取消解析' })
    const retry = page.getByRole('button', { name: '重试' })
    const input = page.getByLabel('磁力链接', { exact: true })

    assert.equal(await page.getByRole('checkbox').count(), 0)
    await settings.click()
    const mode = page.getByLabel('磁力解析方式')
    assert.equal(await mode.inputValue(), 'online')
    await mode.selectOption('bt')
    assert.equal(await fallback.isChecked(), false)
    const dialog = page.getByRole('dialog')
    assert.match(await dialog.innerText(), /真实出口 IP.*移动流量/)
    assert.ok(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth))
    await done.click()
    await input.fill(magnet)
    await submit.click()
    assert.equal(await page.evaluate(() => window.calls[0].fallbackPeers), false)
    await cancel.click()

    // Reload without pressing Done to verify that changes persist immediately.
    await settings.click()
    await fallback.check()
    await page.reload()
    await settings.click()
    assert.equal(await mode.inputValue(), 'bt')
    assert.equal(await fallback.isChecked(), true)
    await done.click()
    await input.fill(magnet)
    await submit.click()
    await page.evaluate(() => window.lookup.report(false))
    await page.getByRole('heading', { name: /系统路由获取目录/ }).waitFor()
    await cancel.click()
    await retry.click()

    // Turning it off changes the next retry, not a lookup already in progress.
    await settings.click()
    await fallback.uncheck()
    await done.click()
    await page.evaluate(() => window.lookup.report(true))
    await page.getByRole('heading', { name: /正在直连 BT 节点/ }).waitFor()
    assert.equal(await page.getByRole('progressbar').getAttribute('aria-valuenow'), '50')
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    await cancel.click()
    await retry.click()
    await page.evaluate(() => window.lookup.finish())
    await page.getByRole('button', { name: /one\.mp4/ }).waitFor()

    const calls = await page.evaluate(() => window.calls)
    const [first, , second, , third] = calls
    assert.equal(new Set([first.id, second.id, third.id]).size, 3)
    assert.deepEqual(calls, [
      { command: 'resolve_magnet', id: first.id, link: magnet, fallbackPeers: true },
      { command: 'cancel_magnet', id: first.id },
      { command: 'resolve_magnet', id: second.id, link: magnet, fallbackPeers: true },
      { command: 'cancel_magnet', id: second.id },
      { command: 'resolve_magnet', id: third.id, link: magnet, fallbackPeers: false },
    ])
    await page.reload()
    await settings.click()
    assert.equal(await fallback.isChecked(), false)
  })

  test(`模拟 ${mobile ? '手机' : '桌面'} IPC，第二轮查找与失败诊断只属于当前请求`, async (t) => {
    const viewport = mobile ? { width: 360, height: 800 } : { width: 1230, height: 830 }
    const page = await openPage(t, viewport, mockNative)
    const report = page.getByLabel('本次解析诊断')
    const retry = page.getByRole('button', { name: '重试' })
    const progress = page.getByRole('progressbar')
    await page.getByRole('button', { name: '设置', exact: true }).click()
    await page.getByLabel('磁力解析方式').selectOption('bt')
    await page.getByRole('checkbox', { name: '失败后尝试直连' }).check()
    await page.getByRole('button', { name: '完成' }).click()
    const saved = await storage(page)
    await page.getByLabel('磁力链接').fill(magnet)
    await page.getByRole('button', { name: /^解析/ }).click()
    await page.evaluate(() => window.lookup.report(false))
    assert.equal(await progress.getAttribute('aria-valuenow'), '50')
    await page.evaluate(() => window.lookup.report(false, {
      phase: 'discovering', dhtRound: 2, dhtReplies: 17,
    }))
    await page.getByText('第 2 轮 · 重新查找分享者').waitFor()
    assert.equal(await progress.getAttribute('aria-valuenow'), null)
    assert.match(await page.locator('[aria-current="step"]').innerText(), /搜索节点/)
    await page.evaluate(() => window.lookup.report(true, { received: 0, total: 0 }))
    await page.getByText('已握手，等待节点提供元数据大小').waitFor()
    assert.equal(await progress.getAttribute('aria-valuenow'), null)
    await page.evaluate(() => window.lookup.report(true, { received: 0, total: 65536 }))
    await page.getByText('已握手，等待首个元数据块').waitFor()
    assert.equal(await progress.getAttribute('aria-valuenow'), '0')
    await page.evaluate(() => window.lookup.report(true))
    await page.evaluate(() => window.lookup.reject({
      message: '未能获取有效目录',
      diagnostics: {
        dhtRound: 2, dhtReplies: 17, peers: 4, trackers: 3, trackerReplies: 1,
        reconnectBlocks: 2,
        system: { 连接被拒绝: 3, 握手超时: 1 },
        direct: { '已收到部分元数据，后续块超时': 2, '大小未知，等待首块超时': 2 },
      },
    }))
    await page.getByRole('alert').filter({ hasText: '未能获取有效目录' }).waitFor()
    assert.deepEqual(await report.locator('dd').allInnerTexts(), ['2 轮', '17 次', '1 / 3', '4 个'])
    assert.match(await report.getByLabel('系统路由').innerText(), /连接被拒绝 3 次\s+握手超时 1 次/)
    assert.match(await report.getByLabel('直连重试').innerText(), /已收到部分元数据，后续块超时 2 次\s+大小未知，等待首块超时 2 次/)
    await report.getByText('已沿原路由尝试重连，保留了 2 个完整元数据块。').waitFor()
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    assert.deepEqual(await storage(page), saved)

    await retry.click()
    assert.equal(await report.count(), 0)
    await page.getByRole('button', { name: '取消解析' }).click()
    await page.getByRole('heading', { name: '已取消解析' }).waitFor()
    assert.equal(await report.count(), 0)
    await retry.click()
    for (const blocks of [0, -1, '2']) {
      await page.evaluate((reconnectBlocks) => window.lookup.reject({
        message: '未能获取有效目录',
        diagnostics: {
          dhtRound: 2, dhtReplies: 8, peers: 1, trackers: 0, trackerReplies: 0,
          system: { 接收元数据中断: 1 }, direct: {}, reconnectBlocks,
        },
      }), blocks)
      await report.waitFor()
      assert.match(await report.getByLabel('系统路由').innerText(), /接收元数据中断 1 次/)
      if (blocks === 0) {
        await report.getByText('断开前未收到完整元数据块，已沿原路由尝试重连。').waitFor()
      } else {
        assert.doesNotMatch(await report.innerText(), /重连/)
      }
      await retry.click()
      assert.equal(await report.count(), 0)
    }
    await page.evaluate(() => window.lookup.reject({
      message: '未找到分享者',
      diagnostics: {
        dhtRound: 2, dhtReplies: 0, peers: 0, trackers: 0, trackerReplies: 0, system: {}, direct: {},
      },
    }))
    await report.waitFor()
    assert.equal(await report.locator('li').count(), 0)
    assert.doesNotMatch(await report.innerText(), /重连/)
    await retry.click()
    await page.evaluate(() => window.lookup.reject('旧版错误消息'))
    await page.getByRole('alert').filter({ hasText: '旧版错误消息' }).waitFor()
    assert.equal(await report.count(), 0)
  })
}

test('在线查询失败或取消后不自动连接 BT，重试保持原方式并忽略旧结果', async (t) => {
  const page = await openPage(t, { width: 360, height: 800 }, mockNative)
  const panel = page.getByLabel('在线解析', { exact: true })
  const retry = panel.getByRole('button', { name: '重试' })
  await page.getByLabel('磁力链接', { exact: true }).fill(magnet)
  await page.getByRole('button', { name: /^解析/ }).click()
  await page.evaluate(() => window.lookup.reject('在线服务暂不可用'))
  await panel.getByRole('alert').filter({ hasText: '在线服务暂不可用' }).waitFor()

  await page.getByRole('button', { name: '设置', exact: true }).click()
  await page.getByLabel('磁力解析方式').selectOption('bt')
  await page.getByRole('checkbox', { name: '失败后尝试直连' }).check()
  await page.getByRole('button', { name: '完成' }).click()
  const saved = await storage(page)
  await retry.click()
  // Simulate a response already on its way when cancel reaches the host.
  await page.evaluate(() => {
    window.finishLate = window.lookup.finish
    window.lookup.reject = () => {}
  })
  await panel.getByRole('button', { name: '取消解析' }).click()
  await panel.getByRole('heading', { name: '已取消解析' }).waitFor()
  await retry.click()
  await page.evaluate(() => window.lookup.finish({
    name: '多文件合集', count: 12, size: null, fileType: 'unknown',
  }))
  await panel.getByRole('heading', { name: '在线摘要' }).waitFor()
  await page.evaluate(() => window.finishLate({
    name: '过期的结果', count: 1, size: 42, fileType: 'text',
  }))
  assert.deepEqual(await panel.locator('dd').allInnerTexts(), ['未知', '12 个', '未知'])
  assert.match(await panel.innerText(), /多文件合集/)
  assert.equal(await page.getByLabel('文件列表').count(), 0)
  assert.deepEqual(await storage(page), saved)
  const calls = await page.evaluate(() => window.calls)
  const [first, second, , third] = calls
  assert.equal(new Set([first.id, second.id, third.id]).size, 3)
  const online = (id) => ({ command: 'lookup_online', hash: 'ab'.repeat(20), id })
  assert.deepEqual(calls, [
    online(first.id), online(second.id), { command: 'cancel_magnet', id: second.id }, online(third.id),
  ])
})

test('本机存储不可写时提示设置未保存，刷新后不自动开启直连', async (t) => {
  const page = await openPage(t, { width: 360, height: 800 }, mockNative)
  await page.evaluate(() => {
    Storage.prototype.setItem = () => { throw new DOMException('Storage unavailable') }
  })
  const settings = page.getByRole('button', { name: '设置', exact: true })
  const choice = page.getByRole('checkbox', { name: '失败后尝试直连' })
  await settings.click()
  const mode = page.getByLabel('磁力解析方式')
  await mode.selectOption('bt')
  await page.getByRole('alert').filter({ hasText: '解析方式未能保存' }).waitFor()
  await choice.check()
  await page.getByRole('alert').filter({ hasText: '设置未能保存' }).waitFor()
  assert.equal(await page.getByText(/设置会保留/).count(), 0)
  await page.reload()
  await settings.click()
  assert.equal(await mode.inputValue(), 'online')
  assert.equal(await choice.isChecked(), false)
})
