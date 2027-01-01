<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import {
  ArrowRight,
  Check,
  ChevronDown,
  ChevronRight,
  CircleHelp,
  FileText,
  Film,
  Folder,
  FolderOpen,
  Image as Picture,
  Info,
  Link2,
  ListFilter,
  Moon,
  Search,
  Settings,
  ShieldCheck,
  Sun,
  X,
  FolderInput,
  FileUp,
  Library,
  RotateCcw,
  Magnet,
  ListTree,
  PanelLeftClose,
  PanelLeftOpen,
} from '@lucide/vue'
import { bytes, inspectMagnet, kind, rows, sample, type Collection, type Entry } from './media'
import {
  cancelMagnet,
  lookupFailure,
  lookupOnline,
  native,
  resolveMagnet,
  supportsPeerFallback,
  type Lookup,
  type MagnetMode,
  type OnlineLookup,
} from './magnet'
import DirectorySummary from './DirectorySummary.vue'
import { parseTorrent } from './torrent'
import MagnetPanel from './MagnetPanel.vue'
import OnlinePanel from './OnlinePanel.vue'
import PreviewPane from './PreviewPane.vue'
import logo from '../brand.svg'
import notices from '../THIRD_PARTY_NOTICES.txt?raw'

const data = ref<Collection>(sample)
const demo = ref(true)
const featured = ref(true)
const current = ref<Entry | null>(sample.files[0])
const magnet = ref<ReturnType<typeof inspectMagnet> | null>(null)
const lookup = ref<Lookup | OnlineLookup | null>(null)
const savedSummary = ref<Extract<OnlineLookup, { status: 'summary' }> | null>(null)
const magnetMode = ref<MagnetMode>('online')
const modeSaveFailed = ref(false)
const fallbackSupported = ref(false)
const fallbackPeers = ref(false)
const fallbackSaveFailed = ref(false)
const fallbackEnabled = computed(() => fallbackSupported.value && fallbackPeers.value)
const usingDirect = computed(() =>
  lookup.value?.mode === 'bt' && lookup.value.status === 'resolving' && lookup.value.direct,
)
// The submitted link stays in memory only, for retrying the same request.
const pendingLink = ref('')
const fromMagnet = ref(false)
let epoch = 0
const link = ref('')
const error = ref('')
const search = ref('')
const filter = ref('all')
const filters = [
  ['all', '全部'],
  ['video', '视频'],
  ['photo', '图片'],
  ['other', '其他'],
]
const collapsed = ref(new Set<string>())
const tree = computed(() => rows(data.value.files, search.value, collapsed.value, filter.value))
const displayed = computed(() => tree.value.flatMap((row) => (row.entry ? [row.entry] : [])))
const selectedIndex = computed(() => displayed.value.findIndex((f) => f.path === current.value?.path))
const total = computed(() => bytes(data.value.files.reduce((n, f) => n + f.size, 0)))
const status = computed(() => {
  if (lookup.value?.mode === 'online') {
    return {
      lead: lookup.value.status === 'resolving' ? '在线查询中' : '在线解析',
      detail: '未连接 BT 网络',
    }
  }
  if (usingDirect.value) return { lead: '直连 BT 节点中', detail: '仅获取目录' }
  if (lookup.value?.status === 'resolving') return { lead: '联网解析中', detail: '仅获取目录' }
  if (!lookup.value && !magnet.value && fromMagnet.value) {
    return { lead: '目录已校验', detail: '未请求媒体分片' }
  }
  return { lead: '本地模式', detail: '未连接 BT 网络' }
})
const fileInput = ref<HTMLInputElement>()
const receiver = ref<HTMLElement>()
const menu = ref<HTMLDialogElement>()
const modal = ref<'settings' | 'help'>('settings')
const light = ref(false)
const seconds = ref(5)
const drag = ref(false)
const showTree = ref(true)
const page = ref(1)
const size = 200
const visible = computed(() => tree.value.slice(0, page.value * size))
const ready = ref(false)
onMounted(async () => {
  try {
    light.value = localStorage.getItem('theme') === 'light'
    const saved = Number(localStorage.getItem('radius'))
    if ([2, 5, 15].includes(saved)) seconds.value = saved
    if (native) {
      if (localStorage.getItem('magnetMode') === 'bt') magnetMode.value = 'bt'
      fallbackPeers.value = localStorage.getItem('fallbackPeers') === 'true'
    }
  } catch {
    /* Local storage is optional in file viewers. */
  }
  ready.value = true
  fallbackSupported.value = await supportsPeerFallback()
})
onBeforeUnmount(() => {
  invalidate()
  clearLookup()
})
watch([light, seconds], () => {
  try {
    localStorage.setItem('theme', light.value ? 'light' : 'dark')
    localStorage.setItem('radius', String(seconds.value))
  } catch {
    /* Use this session's preferences only. */
  }
})
watch([search, filter], () => {
  page.value = 1
  collapsed.value.clear()
})
function toggleFolder(path: string) {
  if (collapsed.value.has(path)) collapsed.value.delete(path)
  else collapsed.value.add(path)
}
function clearView() {
  collapsed.value.clear()
  search.value = ''
  filter.value = 'all'
  page.value = 1
  showTree.value = true
}
// Synchronously invalidate all earlier callbacks, promises and pending file reads.
function invalidate() {
  epoch++
  const state = lookup.value
  if (state?.status === 'resolving') void cancelMagnet(state.id).catch(() => {})
  return epoch
}
function clearLookup() {
  lookup.value = null
  savedSummary.value = null
  pendingLink.value = ''
}
function resetView() {
  invalidate()
  clearView()
  link.value = ''
  error.value = ''
  magnet.value = null
  clearLookup()
}
function clearLink() {
  link.value = ''
  error.value = ''
}
function saveMagnetMode() {
  try {
    localStorage.setItem('magnetMode', magnetMode.value)
    modeSaveFailed.value = false
  } catch {
    modeSaveFailed.value = true
  }
}
function savePeerFallback() {
  try {
    if (fallbackPeers.value) localStorage.setItem('fallbackPeers', 'true')
    else localStorage.removeItem('fallbackPeers')
    fallbackSaveFailed.value = false
  } catch {
    fallbackSaveFailed.value = true
  }
}
function clearFilter() {
  search.value = ''
  filter.value = 'all'
}
function selectType(type: string) {
  clearView()
  filter.value = type
}
function loadSample() {
  menu.value?.close()
  resetView()
  fromMagnet.value = false
  demo.value = true
  data.value = sample
  featured.value = true
  current.value = sample.files[0]
  sampleKey.value++
}
const sampleKey = ref(0)
function choose(item: Entry) {
  featured.value = false
  current.value = item
  if (window.matchMedia('(max-width: 780px)').matches) {
    nextTick(() => receiver.value?.scrollIntoView({ block: 'start' }))
  }
}
function move(step: number) {
  const item = displayed.value[selectedIndex.value + step]
  if (item) choose(item)
}
function openModal(section: 'help' | 'settings') {
  modal.value = section
  menu.value?.showModal()
}
function applyCollection(collection: Collection, magnetSource: boolean) {
  epoch++
  clearView()
  link.value = ''
  error.value = ''
  magnet.value = null
  clearLookup()
  fromMagnet.value = magnetSource
  demo.value = false
  data.value = collection
  current.value = null
  featured.value = false
}
async function startLookup(
  raw: string,
  metadata: { name: string; hash: string },
  mode: MagnetMode,
) {
  if (!native) return
  const id = invalidate()
  pendingLink.value = raw
  error.value = ''
  if (mode === 'online') {
    lookup.value = { ...metadata, mode, status: 'resolving', id }
    try {
      const summary = await lookupOnline(metadata.hash, id)
      if (id === epoch) lookup.value = { ...metadata, mode, status: 'summary', summary }
    } catch (e) {
      if (id !== epoch) return
      const message = typeof e === 'string' && e ? e : '在线查询失败，请稍后重试。'
      lookup.value = { ...metadata, mode, status: 'failed', message }
    }
    return
  }

  const fallback = fallbackEnabled.value
  lookup.value = {
    ...metadata,
    mode,
    status: 'resolving',
    id,
    fallback,
    direct: false,
    phase: 'discovering',
    peers: 0,
    received: 0,
    total: 0,
  }
  try {
    const collection = await resolveMagnet(
      raw,
      id,
      (progress) => {
        const state = lookup.value
        if (id === epoch && state?.mode === 'bt' && state.status === 'resolving') Object.assign(state, progress)
      },
      fallback,
    )
    if (id === epoch) applyCollection(collection, true)
  } catch (e) {
    if (id !== epoch) return
    lookup.value = { ...metadata, mode, status: 'failed', ...lookupFailure(e) }
  }
}
function cancelLookup() {
  const state = lookup.value
  if (!state || state.status !== 'resolving') return
  invalidate()
  lookup.value = { mode: state.mode, status: 'cancelled', name: state.name, hash: state.hash }
}
function retryLookup(mode?: MagnetMode) {
  const state = lookup.value
  const raw = pendingLink.value
  if (!state || state.status === 'resolving' || !raw) return
  if (mode === 'bt' && state.status === 'summary') savedSummary.value = state
  // A retry never silently sends a link to a different destination.
  startLookup(raw, { name: state.name, hash: state.hash }, mode ?? state.mode)
}
function restoreSummary() {
  if (!savedSummary.value || lookup.value?.mode !== 'bt' || lookup.value.status === 'resolving') return
  invalidate()
  lookup.value = savedSummary.value
  savedSummary.value = null
}
function parseLink() {
  let metadata: ReturnType<typeof inspectMagnet>
  try {
    metadata = inspectMagnet(link.value)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '链接解析失败'
    return
  }
  const raw = link.value.trim()
  resetView()
  if (!native) {
    fromMagnet.value = false
    demo.value = false
    data.value = { name: metadata.name, files: [] }
    current.value = null
    magnet.value = metadata
    return
  }
  startLookup(raw, metadata, magnetMode.value)
}
async function openFile(file?: File) {
  if (!file) return
  if (!file.name.toLowerCase().endsWith('.torrent')) {
    error.value = '请选择 .torrent 格式的种子文件'
    return
  }
  if (file.size > 8 * 1024 ** 2) {
    error.value = '请选择不超过 8 MB 的种子文件'
    return
  }
  const ticket = invalidate()
  clearLookup()
  error.value = ''
  try {
    const buffer = await file.arrayBuffer()
    if (ticket !== epoch) return
    const content = parseTorrent(new Uint8Array(buffer))
    if (!content.files.length) throw new Error('此种子没有可显示的文件')
    applyCollection(content, false)
  } catch (e) {
    if (ticket !== epoch) return
    error.value = e instanceof Error ? e.message : '读取文件失败，请检查种子格式'
  }
}
function onFile() {
  const el = fileInput.value!
  openFile(el.files?.[0])
  el.value = ''
}
function drop(e: DragEvent) {
  drag.value = false
  const file = e.dataTransfer?.files[0]
  const text = e.dataTransfer?.getData('text/plain')
  if (file) openFile(file)
  else if (text) link.value = text
}
</script>

<template>
  <div
    class="app"
    :class="{ light, ready }"
    @dragover.prevent="drag = true"
    @drop.prevent="drop"
    @dragleave.self="drag = false"
  >
    <div class="container">
      <header class="top">
        <div class="identity">
          <img :src="logo" alt="" />
          <h1>FramePeek</h1>
          <span>帧览</span>
        </div>
        <div class="group nav push">
          <button v-if="!demo || lookup || magnet" class="sample-link" @click="loadSample">
            <Library :size="16" />查看示例
          </button>
          <button v-else class="sample-link" title="重置示例" @click="loadSample">
            <RotateCcw :size="15" />重置示例
          </button>
          <span class="divider"></span>
          <button class="icon" title="切换主题" aria-label="切换主题" @click="light = !light">
            <Moon v-if="light" /><Sun v-else />
          </button>
          <button class="icon" title="使用说明" aria-label="使用说明" @click="openModal('help')">
            <CircleHelp />
          </button>
          <button class="icon" title="设置" aria-label="设置" @click="openModal('settings')">
            <Settings />
          </button>
        </div>
      </header>
      <form class="source" @submit.prevent="parseLink">
        <div class="input-box">
          <Link2 class="link-icon" :size="21" />
          <input
            v-model="link"
            type="text"
            autocomplete="off"
            autocorrect="off"
            autocapitalize="off"
            spellcheck="false"
            maxlength="16384"
            aria-label="磁力链接"
            placeholder="粘贴磁力链接或拖入种子文件"
            @input="error = ''"
          />
          <button
            v-if="link"
            type="button"
            class="icon clear"
            @click="clearLink"
            title="清空"
            aria-label="清空"
          >
            <X :size="16" />
          </button>
          <button class="primary" type="submit">解析<span>链接</span><ArrowRight :size="17" /></button>
        </div>
        <button
          type="button"
          class="open-file"
          title="打开种子文件"
          aria-label="打开种子文件"
          @click="fileInput?.click()"
        >
          <FolderOpen :size="20" /><span>打开种子</span>
        </button>
        <input
          ref="fileInput"
          hidden
          type="file"
          accept=".torrent,application/x-bittorrent,application/octet-stream"
          @change="onFile"
        />
      </form>
      <p v-if="native" class="source-note">
        <Info :size="14" />
        <span v-if="magnetMode === 'online'">
          <strong>提交方式 · 在线解析</strong>仅向 whatslink.info 发送资源标识，不附带名称或 Tracker。服务可见你的 IP。
        </span>
        <span v-else>
          <strong>提交方式 · BT 解析</strong>仅获取目录。节点和 Tracker 可见你的 IP 和资源标识。
          <span v-if="fallbackEnabled" class="fallback-hint">
            已启用「失败后尝试直连」，可能暴露真实出口 IP 并消耗移动流量。
          </span>
        </span>
      </p>
      <div v-if="error" class="error" role="alert">
        {{ error }}<button class="icon push" aria-label="关闭提示" @click="error = ''"><X /></button>
      </div>
      <OnlinePanel
        v-if="lookup?.mode === 'online'"
        :state="lookup"
        :fallback="fallbackEnabled"
        @cancel="cancelLookup"
        @retry="retryLookup()"
        @directory="retryLookup('bt')"
        @pick="fileInput?.click()"
      />
      <MagnetPanel
        v-else-if="lookup"
        :state="lookup"
        :fallback="fallbackEnabled"
        :can-return="!!savedSummary"
        @back="restoreSummary"
        @cancel="cancelLookup"
        @retry="retryLookup()"
        @pick="fileInput?.click()"
      />
      <div v-else-if="magnet" class="magnet-details panel">
        <Magnet :size="36" />
        <h2>{{ magnet.name }}</h2>
        <code>{{ magnet.hash }}</code>
        <p>
          已在本地识别名称和哈希。网页版不连接 BT 网络，联网获取文件目录需要
          <strong>Windows 或 Android 客户端</strong>。
        </p>
        <button class="open-file" @click="fileInput?.click()">
          <FolderInput :size="18" />改用 .torrent 文件
        </button>
      </div>
      <main v-else class="workspace" :class="{ wide: !showTree, 'no-selection': !current }">
        <aside class="panel library" aria-label="文件列表">
          <header class="bar">
            <ListTree class="subtle" :size="19" />
            <h2>文件列表</h2>
            <span class="counter">{{ data.files.length }}</span>
            <button
              class="icon push fold"
              title="收起列表"
              aria-label="收起列表"
              @click="showTree = false"
            >
              <PanelLeftClose />
            </button>
          </header>
          <div class="tools">
            <div class="find">
              <Search :size="16" /><input
                type="search"
                v-model="search"
                placeholder="搜索文件"
                aria-label="搜索文件"
              />
            </div>
            <label class="filter" :class="{ chosen: filter !== 'all' }" title="按类型筛选">
              <ListFilter :size="17" />{{ filters.find((f) => f[0] === filter)?.[1]
              }}<ChevronDown :size="13" />
              <select aria-label="按类型筛选" v-model="filter">
                <option v-for="f in filters" :key="f[0]" :value="f[0]">{{ f[1] }}</option>
              </select>
            </label>
          </div>
          <div class="tree">
            <div class="root-name">
              <FolderOpen :size="17" /><strong :title="data.name">{{ data.name }}</strong
              ><span v-if="demo" class="demo-tag">示例</span>
            </div>
            <button
              v-for="row in visible"
              :key="row.id"
              type="button"
              :style="{ '--depth': Math.min(6, row.depth) }"
              class="entry"
              :class="[
                row.entry ? kind(row.name) : 'folder',
                { active: row.entry && row.id === current?.path },
              ]"
              :aria-expanded="row.entry ? undefined : !row.closed"
              :aria-pressed="row.entry ? row.id === current?.path : undefined"
              :title="row.id"
              @click="row.entry ? choose(row.entry) : toggleFolder(row.id)"
            >
              <template v-if="!row.entry">
                <component :is="row.closed ? ChevronRight : ChevronDown" :size="14" />
                <component :is="row.closed ? Folder : FolderOpen" :size="17" />
              </template>
              <component
                v-else
                :is="kind(row.name) === 'video' ? Film : kind(row.name) === 'photo' ? Picture : FileText"
                :size="16"
              />
              <span class="filename">{{ row.name }}</span>
              <span v-if="row.entry" class="size">{{ bytes(row.entry.size) }}</span>
            </button>
            <button v-if="visible.length < tree.length" class="more" @click="page++">
              显示更多文件
            </button>
            <div v-if="!visible.length" class="no-results">
              没有匹配的文件<button
                class="more"
                @click="clearFilter"
              >
                清除筛选
              </button>
            </div>
          </div>
          <div class="totals">
            <span>共 {{ data.files.length }} 个文件</span><strong>{{ total }}</strong>
          </div>
        </aside>
        <section ref="receiver" class="receiver">
          <button
            v-if="!showTree"
            class="icon unfold"
            title="展开列表"
            aria-label="展开列表"
            @click="showTree = true"
          >
            <PanelLeftOpen />
          </button>
          <PreviewPane
            v-if="current"
            :key="sampleKey"
            :item="current"
            :demo="demo"
            :initial="featured"
            :seconds="seconds"
            :has-next="selectedIndex >= 0 && selectedIndex < displayed.length - 1"
            :has-prev="selectedIndex > 0"
            @move="move"
            @settings="openModal('settings')"
          />
          <DirectorySummary v-else :data="data" :filter="filter" :total="total" @select="selectType" />
        </section>
      </main>
      <footer :class="{ direct: usingDirect }">
        <ShieldCheck :size="15" />{{ status.lead }}<span class="dot"></span>{{ status.detail
        }}<span class="push version">FramePeek 0.2.6</span>
      </footer>
      <dialog ref="menu" aria-label="选项" @click.self="menu?.close()">
        <div class="dialog-inner">
          <header class="bar">
            <h2>{{ modal === 'settings' ? '设置' : '使用说明' }}</h2>
            <button class="icon push" aria-label="关闭" @click="menu?.close()"><X /></button>
          </header>
          <div v-if="modal === 'settings'" class="dialog-content">
            <template v-if="native">
              <h3><label for="magnet-mode">磁力解析方式</label></h3>
              <select
                id="magnet-mode"
                v-model="magnetMode"
                class="choice"
                aria-label="磁力解析方式"
                @change="saveMagnetMode"
              >
                <option value="online">在线摘要 · whatslink.info</option>
                <option value="bt">BT 节点 · 获取文件目录</option>
              </select>
              <p v-if="magnetMode === 'online'">
                在线服务可见你的 IP 和资源标识。需要完整目录时，可手动连接 BT 节点。
              </p>
              <p v-else>仅通过 BT 网络获取目录，不查询在线服务。节点和 Tracker 可见你的 IP 和资源标识。</p>
              <p v-if="modeSaveFailed" class="mode-warning" role="alert">解析方式未能保存，重启后请重新检查。</p>
            </template>
            <h3>模拟取帧范围</h3>
            <p>选择目标时间前后的片段长度。当前仅计算范围，不会下载视频。</p>
            <button
              v-for="n in [2, 5, 15]"
              :key="n"
              class="choice"
              :class="{ picked: seconds === n }"
              @click="seconds = n"
            >
              前后各 {{ n }} 秒 <Check class="push" v-if="seconds === n" :size="18" />
            </button>
            <div v-if="fallbackSupported" class="network-settings">
              <h3>BT 节点连接</h3>
              <label class="choice fallback-choice" :class="{ picked: fallbackPeers }">
                <input
                  v-model="fallbackPeers"
                  type="checkbox"
                  aria-describedby="fallback-info fallback-privacy"
                  @change="savePeerFallback"
                />
                失败后尝试直连
              </label>
              <p id="fallback-info">
                仅影响 BT 解析。先走系统路由（含 VPN/TUN）。无法获取有效目录时，仅对已尝试过的 BT 节点直连重试一轮。DNS、DHT 和 Tracker 仍走系统路由。
              </p>
              <p id="fallback-privacy">直连可能暴露真实出口 IP 并消耗移动流量。</p>
              <p v-if="fallbackSaveFailed" role="alert">设置未能保存，重启后请重新检查。</p>
              <p v-else>设置会保留，从下次解析或重试起生效。</p>
            </div>
            <button class="primary" @click="menu?.close()">完成</button>
          </div>
          <div v-else class="dialog-content help">
            <h3>磁力链接与种子</h3>
            <template v-if="native">
              <p>粘贴 BT v1 或混合磁力链接，点击「解析」默认查询 whatslink.info。服务只提供资源摘要，无法校验完整目录。应用不加载在线截图。</p>
              <p>需要搜索、筛选文件时，选择「通过 BT 获取目录」，也可在设置中切换默认方式。BT 解析最多等待 60 秒。重试沿用上次的方式。</p>
            </template>
            <p v-else>
              网页版仅在本地识别磁力链接的名称和哈希，不连接 BT 网络。联网获取文件目录需要
              Windows 或 Android 客户端。
            </p>
            <p>直接打开本地 .torrent 文件可离线浏览目录，支持 v1、混合种子和基本的 v2 文件树。元数据上限为 8 MiB。</p>
            <template v-if="fallbackSupported">
              <h3>BT 节点连接</h3>
              <p>
                在设置中开启「失败后尝试直连」后，每次 BT 解析或重试都会先走系统路由（含 VPN/TUN），找到节点却无法获取有效目录时才尝试直连。
              </p>
              <p>Android 未检测到活动 VPN 或找不到可用的底层网络时，会跳过直连。</p>
              <p>直连可能暴露真实出口 IP 并消耗移动流量。DNS、DHT 和 Tracker 仍走系统路由。</p>
            </template>
            <h3>体验示例</h3>
            <p>选择示例视频，点击时间轴或拖动后松开，查看对应时刻的插画。选择照片可直接查看示例图。</p>
            <h3>隐私</h3>
            <p v-if="native">
              在线解析仅向 whatslink.info 发送资源标识。BT 解析会联系 DHT、Tracker 和节点。对方可见你的 IP 和资源标识。取消无法撤回已发出的请求。链接和结果仅保留在内存中。应用不请求媒体分片，不做种。
            </p>
            <p v-else>网页版不连接 BT 网络。</p>
            <p>应用只在本机保存主题、模拟取帧范围<span v-if="native">、磁力解析方式</span><span v-if="fallbackSupported">和失败后直连设置</span>。</p>
            <details>
              <summary>第三方组件许可</summary>
              <pre>{{ notices }}</pre>
            </details>
            <button
              class="primary"
              @click="loadSample"
            >
              打开示例
            </button>
          </div>
        </div>
      </dialog>
    </div>
    <div v-if="drag" class="drop-layer" @dragleave="drag = false">
      <FileUp :size="40" />松开以打开种子文件
    </div>
  </div>
</template>
