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
  Library,
  RotateCcw,
  ListTree,
  PanelLeftClose,
  PanelLeftOpen,
} from '@lucide/vue'
import { bytes, magnetHash, kind, rows, sample, type Entry } from './media'
import { cancelMagnet, lookupOnline, native, type OnlineLookup } from './magnet'
import OnlinePanel from './OnlinePanel.vue'
import PreviewPane from './PreviewPane.vue'
import UpdatePanel from './UpdatePanel.vue'
import { version } from '../package.json'
import logo from '../brand.svg'
import notices from '../THIRD_PARTY_NOTICES.txt?raw'

const featured = ref(true)
const current = ref<Entry>(sample.files[0])
const lookup = ref<OnlineLookup | null>(null)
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
const tree = computed(() => rows(sample.files, search.value, collapsed.value, filter.value))
const displayed = computed(() => tree.value.flatMap((row) => (row.entry ? [row.entry] : [])))
const selectedIndex = computed(() => displayed.value.findIndex((f) => f.path === current.value.path))
const total = bytes(sample.files.reduce((n, f) => n + f.size, 0))
const receiver = ref<HTMLElement>()
const menu = ref<HTMLDialogElement>()
const modal = ref<'settings' | 'help'>('settings')
const light = ref(false)
const seconds = ref(5)
const showTree = ref(true)
const ready = ref(false)
// A dropped file must never replace the WebView document or trigger a lookup.
function blockDrop(event: DragEvent) {
  event.preventDefault()
}
onMounted(() => {
  document.addEventListener('dragover', blockDrop)
  document.addEventListener('drop', blockDrop)
  try {
    light.value = localStorage.getItem('theme') === 'light'
    const saved = Number(localStorage.getItem('radius'))
    if ([2, 5, 15].includes(saved)) seconds.value = saved
  } catch {
    /* Local storage is optional in file viewers. */
  }
  ready.value = true
})
onBeforeUnmount(() => {
  document.removeEventListener('dragover', blockDrop)
  document.removeEventListener('drop', blockDrop)
  invalidate()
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
  collapsed.value.clear()
})
function toggleFolder(path: string) {
  if (collapsed.value.has(path)) collapsed.value.delete(path)
  else collapsed.value.add(path)
}
// A late reply cannot overwrite a newer request or restore cleared data.
function invalidate() {
  epoch++
  const state = lookup.value
  // Release any screenshot URLs and pending image request along with the query.
  if (state?.status === 'resolving' || (state?.status === 'summary' && state.summary.screenshotCount)) {
    void cancelMagnet(state.id).catch(() => {})
  }
  return epoch
}
function clearLink() {
  link.value = ''
  error.value = ''
}
function clearFilter() {
  search.value = ''
  filter.value = 'all'
}
function loadSample() {
  menu.value?.close()
  invalidate()
  lookup.value = null
  clearLink()
  clearFilter()
  collapsed.value.clear()
  showTree.value = true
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
async function startLookup(hash: string) {
  const id = invalidate()
  clearLink()
  lookup.value = { status: 'resolving', id, hash }
  try {
    const summary = await lookupOnline(hash, id)
    if (id === epoch) lookup.value = { status: 'summary', id, summary }
  } catch (e) {
    if (id !== epoch) return
    const message = typeof e === 'string' && e ? e : '在线查询失败，请稍后重试。'
    lookup.value = { status: 'failed', hash, message }
  }
}
function submitLink() {
  try {
    void startLookup(magnetHash(link.value))
  } catch (e) {
    error.value = e instanceof Error ? e.message : '请检查磁力链接'
  }
}
function cancelLookup() {
  const state = lookup.value
  if (state?.status !== 'resolving') return
  invalidate()
  lookup.value = { status: 'cancelled', hash: state.hash }
}
function retryLookup() {
  const state = lookup.value
  if (state?.status === 'failed' || state?.status === 'cancelled') void startLookup(state.hash)
}
</script>

<template>
  <div class="app" :class="{ light, ready }">
    <div class="container">
      <header class="top">
        <div class="identity">
          <img :src="logo" alt="" />
          <h1>FramePeek</h1>
          <span>帧览</span>
        </div>
        <div class="group nav push">
          <button v-if="lookup" class="sample-link" @click="loadSample">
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
      <form v-if="native" class="source" @submit.prevent="submitLink">
        <div class="input-box">
          <Link2 class="link-icon" :size="21" />
          <input
            v-model="link"
            type="text"
            autocomplete="off"
            autocorrect="off"
            autocapitalize="off"
            spellcheck="false"
            aria-label="磁力链接"
            placeholder="粘贴磁力链接，查询资源摘要"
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
          <button class="primary" type="submit">查询<ArrowRight :size="17" /></button>
        </div>
      </form>
      <p v-if="native" class="source-note">
        <Info :size="14" />
        <span>查询将通过 HTTPS 向 whatslink.info 发送资源标识，并自动预览首张截图。服务可见你的 IP。访问 whatslink.link 前会先询问。</span>
      </p>
      <div v-if="error" class="error" role="alert">
        {{ error }}<button class="icon push" aria-label="关闭提示" @click="error = ''"><X /></button>
      </div>
      <OnlinePanel
        v-if="lookup"
        :state="lookup"
        @cancel="cancelLookup"
        @retry="retryLookup"
        @clear="loadSample"
      />
      <main v-else class="workspace" :class="{ wide: !showTree }">
        <aside class="panel library" aria-label="文件列表">
          <header class="bar">
            <ListTree class="subtle" :size="19" />
            <h2>文件列表</h2>
            <span class="counter">{{ sample.files.length }}</span>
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
              <FolderOpen :size="17" /><strong :title="sample.name">{{ sample.name }}</strong
              ><span class="demo-tag">示例</span>
            </div>
            <button
              v-for="row in tree"
              :key="row.id"
              type="button"
              :style="{ '--depth': Math.min(6, row.depth) }"
              class="entry"
              :class="[
                row.entry ? kind(row.name) : 'folder',
                { active: row.entry && row.id === current.path },
              ]"
              :aria-expanded="row.entry ? undefined : !row.closed"
              :aria-pressed="row.entry ? row.id === current.path : undefined"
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
            <div v-if="!tree.length" class="no-results">
              没有匹配的文件<button
                class="more"
                @click="clearFilter"
              >
                清除筛选
              </button>
            </div>
          </div>
          <div class="totals">
            <span>共 {{ sample.files.length }} 个文件</span><strong>{{ total }}</strong>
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
            :key="sampleKey"
            :item="current"
            :initial="featured"
            :seconds="seconds"
            :has-next="selectedIndex >= 0 && selectedIndex < displayed.length - 1"
            :has-prev="selectedIndex > 0"
            @move="move"
            @settings="openModal('settings')"
          />
        </section>
      </main>
      <footer>
        <ShieldCheck :size="15" />{{ lookup ? '在线查询' : '内置示例' }}<span class="dot"></span>
        {{ lookup ? '不下载原文件' : '离线演示' }}
        <span class="push version">FramePeek {{ version }}</span>
      </footer>
      <dialog ref="menu" aria-label="选项" @click.self="menu?.close()">
        <div class="dialog-inner">
          <header class="bar">
            <h2>{{ modal === 'settings' ? '设置' : '使用说明' }}</h2>
            <button class="icon push" aria-label="关闭" @click="menu?.close()"><X /></button>
          </header>
          <div v-show="modal === 'settings'" class="dialog-content">
            <UpdatePanel v-if="native" />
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
            <button class="primary" @click="menu?.close()">完成</button>
          </div>
          <div v-if="modal === 'help'" class="dialog-content help">
            <template v-if="native">
              <h3>查询资源摘要</h3>
              <p>粘贴 v1 或混合磁力链接，点击「查询」。whatslink.info 可提供名称、总大小、文件数和类型。结果未经校验，不含完整目录。</p>
              <h3>查看在线截图</h3>
              <p>查询后自动预览首张可用截图。点击编号切换，点击图片放大。最多列出 12 张，每张限 2 MiB。只能查看现有截图，无法指定视频时间取帧。</p>
              <h3>隐私</h3>
              <p>查询和重试仅通过 HTTPS 发送资源标识。首张截图会自动加载，来自 whatslink.link 的图片须先确认授权。服务可见你的 IP，可能保留请求记录。取消只能停止等待。清除结果会丢弃内存中的截图和本次授权。应用不保存查询历史。</p>
              <h3>应用更新</h3>
              <p>在「设置」中点击「检查更新」查看正式版，或点击「检查测试版」试用新功能。测试版可能不稳定。下载并通过校验后，再选择是否安装。Android 仅支持同签名覆盖安装。</p>
            </template>
            <h3>体验示例</h3>
            <p v-if="!native">离线版仅提供内置示例。请使用 Windows 或 Android 客户端查询资源摘要。</p>
            <p>选择示例视频，点击或拖动时间轴查看插画。选择示例照片可直接查看图片。所有示例均在本机生成。</p>
            <p>应用会记住主题和模拟取帧范围。</p>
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
  </div>
</template>
