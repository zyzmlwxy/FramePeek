<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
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
import { parseTorrent } from './torrent'
import PreviewPane from './PreviewPane.vue'
import logo from '../brand.svg'
import notices from '../THIRD_PARTY_NOTICES.txt?raw'

const data = ref<Collection>(sample)
const demo = ref(true)
const featured = ref(true)
const current = ref<Entry | null>(sample.files[0])
const magnet = ref<ReturnType<typeof inspectMagnet> | null>(null)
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
onMounted(() => {
  try {
    light.value = localStorage.getItem('theme') === 'light'
    const saved = Number(localStorage.getItem('radius'))
    if ([2, 5, 15].includes(saved)) seconds.value = saved
  } catch {
    /* Local storage is optional in file viewers. */
  }
  ready.value = true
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
function resetView() {
  collapsed.value.clear()
  search.value = ''
  filter.value = 'all'
  link.value = ''
  page.value = 1
  error.value = ''
  showTree.value = true
  magnet.value = null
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
  resetView()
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
function parseLink() {
  try {
    const metadata = inspectMagnet(link.value)
    resetView()
    demo.value = false
    magnet.value = metadata
    current.value = null
    data.value = { name: metadata.name, files: [] }
  } catch (e) {
    error.value = e instanceof Error ? e.message : '链接解析失败'
  }
}
async function openFile(file?: File) {
  if (!file) return
  try {
    if (!file.name.toLowerCase().endsWith('.torrent')) throw new Error('请选择 .torrent 格式的种子文件')
    if (file.size > 8 * 1024 ** 2) throw new Error('请选择不超过 8 MB 的种子文件')
    const content = parseTorrent(new Uint8Array(await file.arrayBuffer()))
    if (!content.files.length) throw new Error('此种子没有可显示的文件')
    resetView()
    demo.value = false
    data.value = content
    current.value = null
  } catch (e) {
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
  if (file) openFile(file)
  else if (e.dataTransfer?.getData('text/plain')) link.value = e.dataTransfer.getData('text/plain')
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
          <button v-if="!demo" class="sample-link" @click="loadSample">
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
          <button class="icon" title="预览设置" aria-label="预览设置" @click="openModal('settings')">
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
      <div v-if="error" class="error" role="alert">
        {{ error }}<button class="icon push" aria-label="关闭提示" @click="error = ''"><X /></button>
      </div>
      <div v-if="magnet" class="magnet-details panel">
        <Magnet :size="36" />
        <h2>{{ magnet.name }}</h2>
        <code>{{ magnet.hash }}</code>
        <p>已在本地识别链接。当前版本未连接 BT 网络，无法从磁力链接获取文件列表。</p>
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
          <div v-else class="panel waiting">
            <FileUp :size="40" />
            <h2>已读取 {{ data.files.length }} 个文件</h2>
            <p>选择文件查看信息。当前仅支持本地读取目录。</p>
          </div>
        </section>
      </main>
      <footer>
        <ShieldCheck :size="15" />本地模式<span class="dot"></span>未连接 BT 网络<span
          class="push version"
          >FramePeek 0.1.0</span
        >
      </footer>
      <dialog ref="menu" aria-label="选项" @click.self="menu?.close()">
        <div class="dialog-inner">
          <header class="bar">
            <h2>{{ modal === 'settings' ? '预览设置' : '使用说明' }}</h2>
            <button class="icon push" aria-label="关闭" @click="menu?.close()"><X /></button>
          </header>
          <div v-if="modal === 'settings'" class="dialog-content">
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
          <div v-else class="dialog-content help">
            <h3>浏览种子</h3>
            <p>
              打开本地 .torrent 文件即可查看文件名和大小。支持不超过 8 MB 的 v1
              和混合种子。磁力链接仅识别名称和哈希。
            </p>
            <h3>体验示例</h3>
            <p>选择示例视频，点击时间轴或拖动后松开，查看对应时刻的插画。选择照片可直接查看示例图。</p>
            <h3>隐私</h3>
            <p>当前版本不连接 BT 网络，不保存链接和目录。实际网络预览尚未接入。</p>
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
