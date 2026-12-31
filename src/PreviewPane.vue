<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import {
  ChevronLeft,
  ChevronRight,
  FileText,
  Image as Picture,
  MousePointerClick,
  Film,
  Maximize,
  Clock3,
  Aperture,
  ScanLine,
  X,
  Minimize,
  Info,
} from '@lucide/vue'
import { basename, bytes, kind, plan, timestamp, type Entry } from './media'
import { drawScene } from './scene'

const props = defineProps<{
  item: Entry
  demo: boolean
  initial: boolean
  seconds: number
  hasNext: boolean
  hasPrev: boolean
}>()
const emit = defineEmits<{ move: [step: number]; settings: [] }>()
const type = computed(() => kind(props.item.path))
const title = computed(() => basename(props.item.path))
const duration = computed(() => props.item.duration ?? 0)
const position = ref(62)
const frame = ref<number | null>(null)
const drawing = ref<HTMLCanvasElement>()
const expanded = ref(false)
const canShow = computed(() => props.demo && frame.value !== null && type.value !== 'other')
const schedule = computed(() => plan(duration.value, position.value, props.seconds))
const format = computed(() => title.value.match(/\.([A-Za-z0-9]{1,12})$/)?.[1].toUpperCase() ?? '文件')
const showWindow = computed(() => duration.value && frame.value !== null)
const summary = computed(() => {
  if (!props.demo) return '当前仅提供文件信息，未下载文件内容。'
  return type.value === 'other' ? '暂不支持此文件类型' : '点击下方时间轴，查看对应画面'
})

function draw() {
  if (drawing.value && canShow.value) drawScene(drawing.value, frame.value! / 100, props.item.variant)
}
function selectItem() {
  const photo = type.value === 'photo'
  position.value = photo ? (props.item.at ?? 0.5) * 100 : props.initial ? 62 : 0
  frame.value = props.demo && (props.initial || photo) ? position.value : null
  nextTick(draw)
}
watch(() => props.item, selectItem)
onMounted(selectItem)

function commit() {
  if (!props.demo) return
  if (frame.value !== position.value) {
    frame.value = position.value
    nextTick(draw)
  }
}
function jump(v: number) {
  position.value = v
  commit()
}
function seek(e: PointerEvent) {
  if (e.pointerType === 'mouse' && e.button !== 0) return
  const el = e.currentTarget as HTMLElement
  const bounds = el.getBoundingClientRect()
  const read = (p: PointerEvent) => {
    position.value = Math.min(
      100,
      Math.max(0, Math.round(((p.clientX - bounds.left) / bounds.width) * 1000) / 10),
    )
  }
  el.setPointerCapture(e.pointerId)
  read(e)
  el.onpointermove = read
  el.onpointerup = (p) => {
    read(p)
    commit()
    el.onpointermove = el.onpointerup = el.onpointercancel = null
  }
  el.onpointercancel = () => {
    position.value = frame.value ?? 0
    el.onpointermove = el.onpointerup = el.onpointercancel = null
  }
}
function closeExpanded(e: KeyboardEvent) {
  if (e.key === 'Escape') expanded.value = false
}
onMounted(() => window.addEventListener('keydown', closeExpanded))
onBeforeUnmount(() => window.removeEventListener('keydown', closeExpanded))
</script>

<template>
  <section class="panel viewer" :class="{ expanded }" aria-label="文件预览">
    <header class="bar viewer-head">
      <component
        :is="type === 'video' ? Film : type === 'photo' ? Picture : FileText"
        class="subtle"
        :size="19"
      />
      <h2 :title="item.path">{{ title }}</h2>
      <span class="file-info">{{ bytes(item.size) }}</span>
      <div class="push group">
        <button
          class="icon"
          title="上一个文件"
          aria-label="上一个文件"
          :disabled="!hasPrev"
          @click="emit('move', -1)"
        >
          <ChevronLeft />
        </button>
        <button
          class="icon"
          title="下一个文件"
          aria-label="下一个文件"
          :disabled="!hasNext"
          @click="emit('move', 1)"
        >
          <ChevronRight />
        </button>
        <span class="divider"></span>
        <button
          class="icon"
          :title="expanded ? '退出大图' : '放大预览'"
          :aria-label="expanded ? '退出大图' : '放大预览'"
          @click="expanded = !expanded"
        >
          <component :is="expanded ? Minimize : Maximize" />
        </button>
      </div>
    </header>
    <div class="view-body">
      <div class="screen" :class="{ blank: !canShow }">
        <canvas v-show="canShow" ref="drawing" :aria-label="'示例画面 ' + title" role="img"></canvas>
        <template v-if="canShow">
          <div class="overlay-tag">
            <Aperture :size="14" />示例{{ type === 'video' ? '帧' : '图片' }}
          </div>
          <div v-if="type === 'video'" class="timecode">
            {{ timestamp(plan(duration, frame ?? 0, seconds).target) }}
          </div>
          <div class="format-tag">{{ format }}</div>
        </template>
        <div v-else class="placeholder">
          <ScanLine v-if="type === 'video' && demo" :size="42" />
          <Info v-else :size="36" />
          <h3 v-if="!demo" class="path-detail">{{ item.path }}</h3>
          <h3 v-else>{{ type === 'video' ? '等待选择画面' : title }}</h3>
          <span>{{ summary }}</span>
        </div>
      </div>
      <div v-if="type === 'video'" class="controls">
        <div class="line">
          <strong class="percent">{{ position }}%</strong>
          <div v-if="duration" class="clock">
            {{ timestamp(schedule.target) }} <span>/ {{ timestamp(duration) }}</span>
          </div>
          <div v-else class="file-info">时长未知</div>
          <button class="window-setting push" @click="emit('settings')" title="调整预览范围">
            <Clock3 :size="14" /> 前后 {{ seconds }} 秒
          </button>
        </div>
        <div class="slider" :style="{ '--pos': position + '%' }" @pointerdown.prevent="seek">
          <div class="track">
            <div class="fill"></div>
            <div class="thumb"></div>
          </div>
          <input
            aria-label="选择预览位置"
            type="range"
            min="0"
            max="100"
            step="0.1"
            v-model.number="position"
            @input="commit"
            @change="commit"
          />
        </div>
        <div class="markers">
          <button v-for="v in [0, 25, 50, 75, 100]" :key="v" @click="jump(v)">{{ v }}%</button>
        </div>
        <div class="hint">
          <MousePointerClick :size="15" /> {{ showWindow ? '模拟取帧范围' : '点击或拖动时间轴选择位置' }}
          <span v-if="showWindow">{{ timestamp(schedule.start) }} – {{ timestamp(schedule.end) }}</span>
          <span v-else-if="!demo">仅演示定位</span>
        </div>
      </div>
      <div v-else class="image-details">
        <span>{{ format }}</span><span>{{ bytes(item.size) }}</span>
        <span v-if="canShow">1440 × 810</span>
      </div>
    </div>
    <button v-if="expanded" class="exit icon" aria-label="关闭放大预览" @click="expanded = false">
      <X />
    </button>
  </section>
</template>
