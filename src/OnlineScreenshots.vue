<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { ChevronUp, Image, Images, Maximize, RotateCcw, X } from '@lucide/vue'
import { cancelScreenshot, loadScreenshot } from './magnet'

const props = defineProps<{ queryId: number; count: number; external: number[] }>()
type Shot =
  | { status: 'loading'; index: number; id: number }
  | { status: 'ready'; index: number; src: string }
  | { status: 'failed'; index: number; message: string }

const view = ref<Shot | null>(null)
const screen = ref<HTMLElement>()
const viewer = ref<HTMLDialogElement>()
const expanded = ref(false)
const permission = ref<HTMLDialogElement>()
const allowed = ref(false)
let pendingIndex = 0
const cache = new Map<number, string>()
let sequence = 0
watch(screen, (el) => el?.scrollIntoView({ block: 'nearest' }), { flush: 'post' })

// The panel is keyed by query ID and only mounted for a nonempty gallery.
onMounted(() => { void select(0) })

function collapse() {
  if (view.value?.status === 'loading') {
    void cancelScreenshot(props.queryId, view.value.id).catch(() => {})
  }
  view.value = null
}

function show(index: number, src: string) {
  // Keep the three most recently viewed screenshots in this query only.
  cache.delete(index)
  cache.set(index, src)
  if (cache.size > 3) cache.delete(cache.keys().next().value!)
  view.value = { status: 'ready', index, src }
}

async function select(index: number) {
  if (view.value?.index === index && view.value.status !== 'failed') return
  const external = props.external.includes(index)
  if (external && !allowed.value) {
    pendingIndex = index
    permission.value?.showModal()
    return
  }
  collapse()
  const cached = cache.get(index)
  if (cached) return show(index, cached)
  const id = ++sequence
  view.value = { status: 'loading', index, id }
  try {
    const src = await loadScreenshot(props.queryId, index, id, external && allowed.value)
    if (view.value?.status === 'loading' && view.value.id === id) show(index, src)
  } catch (err) {
    if (view.value?.status !== 'loading' || view.value.id !== id) return
    const message = typeof err === 'string' && err ? err : '截图加载失败，请重试。'
    view.value = { status: 'failed', index, message }
  }
}

function grant() {
  permission.value?.close()
  allowed.value = true
  void select(pendingIndex)
}

function brokenImage(event: Event) {
  const shot = view.value
  if (shot?.status !== 'ready' || (event.target as HTMLImageElement).src !== shot.src) return
  cache.delete(shot.index)
  view.value = { status: 'failed', index: shot.index, message: '无法显示这张截图。' }
}

function enlarge() {
  expanded.value = true
  viewer.value?.showModal()
}

// App invalidates the entire Rust query when this keyed view is replaced.
onBeforeUnmount(() => {
  view.value = null
  cache.clear()
})
</script>

<template>
  <section class="shots" aria-label="截图预览">
    <header class="group">
      <Images :size="18" class="subtle" />
      <h3>截图预览</h3>
      <span class="counter">{{ count }} 张</span>
      <button v-if="view && view.status !== 'loading'" class="push fold-shot" @click="collapse">
        <ChevronUp :size="16" />收起截图
      </button>
    </header>
    <p class="metric-note">
      首张自动预览，点击编号切换。每张最多 2 MiB。{{ external.length
        ? (allowed ? '本次已允许访问 whatslink.link。' : '访问 whatslink.link 前会先询问。')
        : '图片来自 whatslink.info。' }}
    </p>
    <dialog ref="permission" aria-label="允许加载外站截图" @click.self="permission?.close()">
      <div class="dialog-content">
        <h3>允许加载外站截图吗？</h3>
        <p>这张截图来自 <strong>whatslink.link</strong>。该网站可见你的出口 IP 和图片路径，可能保留访问记录。</p>
        <p>授权仅对本次查询有效，其他截图仍需点击才加载。</p>
        <div class="magnet-actions">
          <button class="magnet-button" @click="permission?.close()">取消</button>
          <button class="magnet-button accent" @click="grant">允许并加载</button>
        </div>
      </div>
    </dialog>
    <div v-if="view" ref="screen" class="screen" :class="{ blank: view.status !== 'ready' }">
      <template v-if="view.status === 'ready'">
        <button :key="view.index" class="preview" aria-label="放大截图" title="放大截图" @click="enlarge">
          <img :src="view.src" :alt="'截图 ' + (view.index + 1)" @error="brokenImage" />
          <span class="overlay-tag">截图 {{ view.index + 1 }} / {{ count }}</span>
          <span class="format-tag"><Maximize :size="16" /></span>
        </button>
        <dialog ref="viewer" class="shot-viewer" aria-label="查看大图" @close="expanded = false">
          <img v-if="expanded" :src="view.src" :alt="'截图 ' + (view.index + 1)" />
          <button class="icon" aria-label="关闭大图" @click="viewer?.close()"><X /></button>
        </dialog>
      </template>
      <div v-else-if="view.status === 'loading'" class="placeholder">
        <p role="status">正在加载截图 {{ view.index + 1 }}</p>
        <div class="progress unknown"><div class="progress-fill"></div></div>
        <button class="magnet-button" @click="collapse"><X :size="16" />取消加载</button>
      </div>
      <div v-else class="placeholder">
        <p role="alert">{{ view.message }}</p>
        <button class="magnet-button" @click="select(view.index)">
          <RotateCcw :size="16" />重试加载
        </button>
      </div>
    </div>
    <div class="choices" role="group" aria-label="选择截图">
      <button
        v-for="n in count"
        :key="n"
        :aria-pressed="view?.index === n - 1"
        @click="select(n - 1)"
      >
        <Image :size="15" />截图 {{ n }}
      </button>
    </div>
  </section>
</template>

<style scoped>
.shots {
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
.group {
  gap: 9px;
  min-height: 32px;
}
h3 {
  font-size: 15px;
  font-weight: 620;
}
.fold-shot {
  color: var(--soft);
  font-size: 13px;
  min-height: 32px;
  gap: 4px;
}
.choices {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(88px, 1fr));
  gap: 8px;
  margin-top: 10px;
}
.choices button {
  gap: 6px;
  min-height: 42px;
  border-radius: 9px;
  border: 1px solid var(--line2);
  background: var(--well);
  font-size: 13px;
  color: var(--soft);
}
.choices button:hover {
  border-color: var(--faint);
}
.choices [aria-pressed='true'] {
  background: var(--accent-bg);
  border-color: var(--accent);
  color: var(--accent);
}
.screen {
  margin-top: 12px;
  min-height: 150px;
  max-height: 46dvh;
  scroll-margin: 14px;
}
.progress {
  width: 140px;
  height: 5px;
}
.preview {
  cursor: zoom-in;
  position: absolute;
  inset: 0;
}
.preview:focus-visible {
  outline-offset: -3px;
}
img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: contain;
}
.format-tag {
  display: flex;
  padding: 8px;
}
.magnet-actions {
  justify-content: flex-end;
}
.shot-viewer {
  width: 100vw;
  height: 100dvh;
  max-width: none;
  max-height: none;
  border: none;
  border-radius: 0;
  background: #08090c;
  padding: env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom)
    env(safe-area-inset-left);
}
dialog .icon {
  position: absolute;
  top: calc(env(safe-area-inset-top) + 12px);
  right: calc(env(safe-area-inset-right) + 12px);
  width: 42px;
  height: 42px;
  color: white;
  background: #10141cbd;
}
@media (max-width: 480px) {
  .choices {
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 6px;
  }
  .choices button {
    font-size: 12px;
  }
  .choices svg {
    display: none;
  }
}
@media (min-width: 960px) {
  .shots {
    grid-column: 2;
    grid-row: 1 / span 5;
    border-top: 0;
    border-left: 1px solid var(--line);
    padding: 0 0 0 24px;
  }
}
</style>
