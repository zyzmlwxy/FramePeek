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
    assert.equal(await page.getByRole('checkbox').count(), 0)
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

test('模拟 Windows IPC：仅本次直连在提交后复位，取消后重试使用系统路由', async (t) => {
  const page = await openPage(t, undefined, (metadata) => {
    window.isTauri = true
    window.calls = []
    let cancel
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      async invoke(command, args) {
        if (command === 'supports_peer_direct') return true
        const { id, link, directPeers, progress } = args
        if (command === 'cancel_magnet') {
          window.calls.push({ command, id })
          return cancel('已取消解析')
        }
        if (command !== 'resolve_magnet') throw new Error(command)
        window.calls.push({ command, id, link, directPeers })
        if (window.calls.length > 1) return new TextEncoder().encode(metadata).buffer
        progress.onmessage({ phase: 'metadata', peers: 1, received: 1, total: 2 })
        return new Promise((_, reject) => { cancel = reject })
      },
    }
  })
  const choice = page.getByRole('checkbox')
  assert.equal(await choice.isChecked(), false)
  await page.getByLabel('磁力链接').fill(magnet)
  await choice.check()
  await page.getByRole('button', { name: /^解析/ }).click()
  assert.equal(await choice.isChecked(), false)
  assert.equal(await page.getByRole('progressbar').getAttribute('aria-valuenow'), '50')
  await page.getByRole('button', { name: '取消解析' }).click()
  await page.getByRole('button', { name: '重试' }).click()
  await page.getByRole('button', { name: /one\.mp4/ }).waitFor()
  const calls = await page.evaluate(() => window.calls)
  const [first, , retry] = calls
  assert.notEqual(first.id, retry.id)
  assert.deepEqual(calls, [
    { command: 'resolve_magnet', id: first.id, link: magnet, directPeers: true },
    { command: 'cancel_magnet', id: first.id },
    { command: 'resolve_magnet', id: retry.id, link: magnet, directPeers: false },
  ])
})
