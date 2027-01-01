<script setup lang="ts">
import { computed } from 'vue'
import { ArrowLeft, Check, FolderInput, Info, RotateCcw, Search, X } from '@lucide/vue'
import { bytes } from './media'

import type { Lookup, Progress } from './magnet'

const props = defineProps<{ state: Lookup; fallback: boolean; canReturn: boolean }>()
const emit = defineEmits<{ cancel: []; retry: []; pick: []; back: [] }>()

const steps: { key: Progress['phase']; label: string; hint: string }[] = [
  { key: 'discovering', label: '搜索节点', hint: '正在查找分享该资源的节点' },
  { key: 'connecting', label: '连接', hint: '正在连接节点，准备请求元数据' },
  { key: 'metadata', label: '接收元数据', hint: '正在接收文件目录' },
]
const resolving = computed(() => (props.state.status === 'resolving' ? props.state : null))
const active = computed(() => steps.findIndex((item) => item.key === resolving.value?.phase))
const step = computed(() => (active.value >= 0 ? steps[active.value] : steps[0]))
const percent = computed(() => {
  const state = resolving.value
  if (state?.phase !== 'metadata' || state.total <= 0) return null
  return Math.min(100, Math.max(0, Math.floor((state.received / state.total) * 100)))
})
const amount = computed(() => {
  const state = resolving.value
  if (!state) return ''
  return state.total > 0
    ? `${bytes(state.received)} / ${bytes(state.total)}`
    : `${bytes(state.received)} / 大小未知`
})
const heading = computed(() => {
  if (props.state.status === 'resolving') {
    if (props.state.direct) return '系统路由未取得目录，正在直连 BT 节点'
    return props.state.fallback ? '正在通过系统路由获取目录' : '正在获取文件目录'
  }
  return props.state.status === 'failed' ? '未能获取文件目录' : '已取消解析'
})
const peers = computed(() => (props.state.status === 'resolving' ? props.state.peers : 0))
const round = computed(() => resolving.value?.dhtRound ?? 0)
const searching = computed(() => resolving.value?.phase === 'discovering' && round.value > 0)
const replies = computed(() => resolving.value?.dhtReplies ?? 0)
const readingHint = computed(() => {
  const state = resolving.value
  if (state?.phase === 'metadata' && state.received === 0) {
    return state.total ? '已握手，等待首个元数据块' : '已握手，等待节点提供元数据大小'
  }
  if (!searching.value) return step.value.hint
  return round.value === 2
    ? '第 2 轮 · 重新查找分享者'
    : '第 1 轮 · 正在查找分享者'
})
const note = computed(() => {
  if (!searching.value) return '进度按单个节点提供的元数据计算，不含查找节点和重试所用流量。'
  if (round.value === 2) return '首轮未取得目录，正在通过 DHT 查找新的分享者地址。'
  return 'DHT 节点会帮助查找资源。找到分享者后，才能向对方请求目录。'
})
const diagnostics = computed(() => props.state.status === 'failed' ? props.state.diagnostics : undefined)
const failures = computed(() => {
  const stats = diagnostics.value
  if (!stats) return []
  return [
    { label: '系统路由', counts: stats.system },
    { label: '直连重试', counts: stats.direct },
  ].map(({ label, counts }) => ({
    label,
    entries: Object.entries(counts).filter(([, count]) => count > 0),
  })).filter((group) => group.entries.length)
})
const message = computed(() =>
  props.state.status === 'failed' ? props.state.message : '解析已取消，未获取文件目录。',
)
const resultRole = computed(() => (props.state.status === 'failed' ? 'alert' : 'status'))
const symbol = computed(() =>
  props.state.status === 'resolving' ? Search : props.state.status === 'failed' ? Info : X,
)
</script>

<template>
  <section class="panel magnet-panel" aria-label="磁力链接解析">
    <header class="magnet-intro">
      <span class="magnet-symbol" :class="state.status">
        <component :is="symbol" :size="21" />
      </span>
      <div class="magnet-heading">
        <h2 :class="{ direct: resolving?.direct }" aria-live="polite">{{ heading }}</h2>
        <p class="magnet-name" :title="state.name">{{ state.name }}</p>
      </div>
    </header>
    <code class="magnet-hash">{{ state.hash }}</code>

    <template v-if="state.status === 'resolving'">
      <ol class="stages" aria-label="解析阶段">
        <li
          v-for="(item, i) in steps"
          :key="item.key"
          :class="{ done: i < active, active: i === active }"
          :aria-current="i === active ? 'step' : undefined"
        >
          <span class="stage-mark">
            <Check v-if="i < active" :size="13" />
            <template v-else>{{ i + 1 }}</template>
          </span>
          <span>{{ item.label }}</span>
        </li>
      </ol>
      <div class="reading">
        <span aria-live="polite">{{ readingHint }}</span>
        <strong v-if="percent !== null" class="reading-percent">{{ percent }}%</strong>
      </div>
      <div
        class="progress"
        :class="{ unknown: percent === null }"
        role="progressbar"
        aria-label="元数据接收进度"
        aria-valuemin="0"
        aria-valuemax="100"
        :aria-valuenow="percent ?? undefined"
      >
        <div
          class="progress-fill"
          :key="percent === null ? 'search' : 'receive'"
          :style="percent === null ? undefined : { width: percent + '%' }"
        ></div>
      </div>
      <dl class="reading-stats">
        <template v-if="searching">
          <div>
            <dt>DHT 回复</dt>
            <dd>{{ replies }} 次</dd>
          </div>
          <div>
            <dt>已发现分享者</dt>
            <dd>{{ peers }} 个</dd>
          </div>
        </template>
        <template v-else>
          <div>
            <dt>候选分享者</dt>
            <dd>{{ peers }} 个</dd>
          </div>
          <div>
            <dt>元数据</dt>
            <dd>{{ amount }}</dd>
          </div>
        </template>
      </dl>
      <p class="metric-note">
        <Info :size="14" />
        <span>
          {{ note }}
          <span v-if="state.fallback" class="fallback-hint">
            本次允许失败后尝试直连，可能暴露真实出口 IP 并消耗移动流量。
          </span>
        </span>
      </p>
      <div class="magnet-actions">
        <button type="button" class="magnet-button" @click="emit('cancel')">
          <X :size="16" />取消解析
        </button>
      </div>
    </template>

    <template v-else>
      <p class="magnet-result" :class="state.status" :role="resultRole">{{ message }}</p>
      <section v-if="diagnostics" class="diagnostics" aria-label="本次解析诊断">
        <dl class="reading-stats">
          <div>
            <dt>DHT 查找</dt>
            <dd>{{ diagnostics.dhtRound }} 轮</dd>
          </div>
          <div>
            <dt>DHT 回复</dt>
            <dd>{{ diagnostics.dhtReplies }} 次</dd>
          </div>
          <div>
            <dt>有效 Tracker 回复</dt>
            <dd v-if="diagnostics.trackers" title="有效回复数 / 链接中的 Tracker 数">
              {{ diagnostics.trackerReplies }} / {{ diagnostics.trackers }}
            </dd>
            <dd v-else>链接未附带</dd>
          </div>
          <div>
            <dt>候选地址（去重）</dt>
            <dd>{{ diagnostics.peers }} 个</dd>
          </div>
        </dl>
        <div v-for="group in failures" :key="group.label" class="failure-group">
          <h3>{{ group.label }}</h3>
          <ul :aria-label="group.label">
            <li v-for="[reason, count] in group.entries" :key="reason">
              {{ reason }} <strong>{{ count }} 次</strong>
            </li>
          </ul>
        </div>
        <p v-if="diagnostics.reconnectBlocks !== undefined" class="failure-group metric-note">
          {{ diagnostics.reconnectBlocks
            ? `已沿原路由尝试重连，保留了 ${diagnostics.reconnectBlocks} 个完整元数据块。`
            : '断开前未收到完整元数据块，已沿原路由尝试重连。' }}
        </p>
      </section>
      <p class="metric-note">
        <Info :size="14" />
        <span>
          重试仍通过 BT 获取目录，节点和 Tracker 可见你的 IP 和资源标识。
          <span v-if="fallback" class="fallback-hint">已开启失败后尝试直连，可能暴露真实出口 IP 并消耗移动流量。</span>
        </span>
      </p>
      <div class="magnet-actions">
        <button v-if="canReturn" type="button" class="magnet-button" @click="emit('back')">
          <ArrowLeft :size="16" />返回在线摘要
        </button>
        <button type="button" class="magnet-button accent" @click="emit('retry')">
          <RotateCcw :size="16" />重试
        </button>
        <button type="button" class="magnet-button" @click="emit('pick')">
          <FolderInput :size="16" />改用 .torrent 文件
        </button>
      </div>
    </template>
  </section>
</template>
