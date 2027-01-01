<script setup lang="ts">
import { computed } from 'vue'
import { Cloud, FolderInput, Info, ListTree, RotateCcw, X } from '@lucide/vue'
import type { OnlineLookup } from './magnet'
import { bytes } from './media'

const props = defineProps<{ state: OnlineLookup; fallback: boolean }>()
const emit = defineEmits<{ cancel: []; retry: []; directory: []; pick: [] }>()
const heading = {
  resolving: '正在查询在线摘要',
  summary: '在线摘要',
  failed: '未能获取在线摘要',
  cancelled: '已取消解析',
}
const types = new Map([
  ['folder', '文件夹'],
  ['video', '视频'],
  ['text', '文本'],
  ['image', '图片'],
  ['audio', '音频'],
  ['archive', '压缩包'],
  ['font', '字体'],
  ['document', '文档'],
])
const summary = computed(() => props.state.status === 'summary' ? props.state.summary : null)
</script>

<template>
  <section class="panel magnet-panel online-panel" aria-label="在线解析">
    <header class="magnet-intro">
      <span class="magnet-symbol" :class="state.status"><Cloud :size="22" /></span>
      <div class="magnet-heading">
        <h2 aria-live="polite">{{ heading[state.status] }}</h2>
        <p class="magnet-name">{{ summary ? '来自' : '查询服务' }} whatslink.info</p>
      </div>
    </header>
    <template v-if="state.status === 'resolving'">
      <p class="magnet-name"><bdi>{{ state.name }}</bdi></p>
      <div class="progress unknown" role="progressbar" aria-label="在线查询进度">
        <div class="progress-fill"></div>
      </div>
      <div class="magnet-actions">
        <button class="magnet-button" @click="emit('cancel')"><X :size="16" />取消解析</button>
      </div>
    </template>
    <template v-else>
      <template v-if="summary">
        <h3 class="online-name"><bdi>{{ summary.name || '服务未提供资源名称' }}</bdi></h3>
        <dl class="reading-stats online-stats">
          <div>
            <dt>总大小</dt>
            <dd>{{ summary.size === null ? '未知' : bytes(summary.size) }}</dd>
          </div>
          <div>
            <dt>文件数量</dt>
            <dd>{{ summary.count === null ? '未知' : summary.count + ' 个' }}</dd>
          </div>
          <div>
            <dt>资源类型</dt>
            <dd>{{ types.get(summary.fileType) ?? '未知' }}</dd>
          </div>
        </dl>
        <p class="metric-note">
          <Info :size="14" />仅显示服务返回的摘要，未校验种子信息，不含文件目录。
        </p>
      </template>
      <p v-else-if="state.status === 'failed'" class="magnet-result failed" role="alert">
        {{ state.message }}
      </p>
      <p v-else class="magnet-result">已停止等待。发送给服务的请求无法撤回。</p>
      <p v-if="!summary" class="metric-note">
        <Info :size="14" />重试仍向 whatslink.info 发送资源标识，服务可见你的 IP。
      </p>
      <div class="online-options">
        <p class="metric-note">
          <ListTree :size="15" />
          <span>
            通过 BT 获取目录时，节点和 Tracker 可见你的 IP 和资源标识。
            <span v-if="fallback" class="fallback-hint">已开启失败后尝试直连，可能暴露真实出口 IP 并消耗移动流量。</span>
          </span>
        </p>
        <div class="magnet-actions">
          <button v-if="!summary" class="magnet-button accent" @click="emit('retry')">
            <RotateCcw :size="16" />重试
          </button>
          <button class="magnet-button" :class="{ accent: summary }" @click="emit('directory')">
            <ListTree :size="16" />通过 BT 获取目录
          </button>
          <button class="magnet-button" @click="emit('pick')">
            <FolderInput :size="16" />改用 .torrent 文件
          </button>
        </div>
      </div>
    </template>
  </section>
</template>

<style scoped>
.online-name {
  font-size: 18px;
  line-height: 1.45;
  font-weight: 620;
}
.online-stats {
  grid-template-columns: 1.2fr 1fr 1fr;
}
.online-options {
  border-top: 1px solid var(--line);
  padding-top: 16px;
  margin-top: auto;
}
.online-options .magnet-actions {
  margin-top: 12px;
}
@media (max-width: 480px) {
  .online-name {
    font-size: 16px;
  }
  .online-stats {
    gap: 6px;
  }
  .online-stats div {
    padding: 8px;
  }
  .online-options .magnet-actions {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(145px, 100%), 1fr));
  }
  .online-options .magnet-button {
    padding: 0 6px;
    gap: 5px;
  }
  .online-options .magnet-button:nth-child(3) {
    grid-column: 1 / -1;
  }
}
</style>
