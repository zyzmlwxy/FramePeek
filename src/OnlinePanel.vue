<script setup lang="ts">
import { computed } from 'vue'
import { Cloud, Info, RotateCcw, X } from '@lucide/vue'
import type { OnlineLookup } from './magnet'
import { bytes } from './media'
import OnlineScreenshots from './OnlineScreenshots.vue'

const props = defineProps<{ state: OnlineLookup }>()
const emit = defineEmits<{ cancel: []; retry: []; clear: [] }>()
const heading = {
  resolving: '正在查询在线摘要',
  summary: '在线摘要',
  failed: '未能获取在线摘要',
  cancelled: '已取消查询',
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
const screenshotNotice = computed(() => {
  if (summary.value?.screenshotCount) return ''
  switch (summary.value?.screenshotIssue) {
    case 'none': return 'Whatslink 未提供这条资源的截图。'
    case 'blocked': return '截图地址不在允许范围内，已拦截。'
    case 'invalid': return 'Whatslink 返回的截图信息格式异常。'
    default: return '暂无可用截图。'
  }
})
</script>

<template>
  <section class="panel magnet-panel" :class="{ 'with-shots': summary?.screenshotCount }" aria-label="在线解析">
    <header class="magnet-intro">
      <span class="magnet-symbol" :class="state.status"><Cloud :size="22" /></span>
      <div class="magnet-heading">
        <h2 aria-live="polite">{{ heading[state.status] }}</h2>
        <p class="magnet-name">{{ summary ? '来自' : '查询服务' }} whatslink.info</p>
      </div>
    </header>
    <template v-if="state.status === 'resolving'">
      <div class="progress unknown" role="progressbar" aria-label="在线查询进度">
        <div class="progress-fill"></div>
      </div>
      <div class="magnet-actions">
        <button class="magnet-button" @click="emit('cancel')"><X :size="16" />取消查询</button>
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
          <Info :size="14" />摘要未经校验，不含完整文件目录。{{ screenshotNotice }}
        </p>
        <OnlineScreenshots
          v-if="state.status === 'summary' && summary.screenshotCount"
          :key="state.id"
          :query-id="state.id"
          :count="summary.screenshotCount"
          :external="summary.externalScreenshots"
        />
      </template>
      <p v-else-if="state.status === 'failed'" class="magnet-result failed" role="alert">
        {{ state.message }}
      </p>
      <p v-else class="magnet-result">已停止等待。发送给服务的请求无法撤回。</p>
      <p v-if="!summary" class="metric-note">
        <Info :size="14" />重试仍向 whatslink.info 发送资源标识，服务可见你的 IP。
      </p>
      <div class="magnet-actions">
        <button v-if="!summary" class="magnet-button accent" @click="emit('retry')">
          <RotateCcw :size="16" />重试
        </button>
        <button class="magnet-button" @click="emit('clear')">
          <X :size="16" />清除结果
        </button>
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
@media (min-width: 960px) {
  .with-shots {
    display: grid;
    grid-template-columns: minmax(308px, 34%) minmax(0, 1fr);
    grid-template-rows: auto auto auto auto 1fr;
    align-items: start;
    column-gap: 24px;
    padding: 24px;
  }
  .with-shots .online-stats {
    gap: 6px;
  }
  .with-shots .online-stats div {
    padding: 9px;
  }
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
}
</style>
