<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue'
import { Channel, invoke } from '@tauri-apps/api/core'
import { Download, PackageCheck, RefreshCw, X } from '@lucide/vue'
import { version } from '../package.json'
import { bytes } from './media'

type Release = { version: string; size: number; platform: 'android' | 'windows' }
type Check =
  | ({ status: 'available' } & Release)
  | { status: 'current' | 'unpublished' | 'missing'; version: string | null }
type Stage = 'idle' | 'checking' | 'available' | 'downloading' | 'ready' | 'installing' | 'restarting'

const stage = ref<Stage>('idle')
const release = ref<Release | null>(null)
const received = ref(0)
const message = ref('')
const error = ref('')
const percent = computed(() => release.value ? Math.floor(100 * received.value / release.value.size) : 0)
let requestId = 0

async function check() {
  if (stage.value !== 'idle' && stage.value !== 'available' && stage.value !== 'ready') return
  const id = ++requestId
  stage.value = 'checking'
  release.value = null
  error.value = ''
  message.value = '正在检查更新…'
  try {
    const answer = await invoke<Check>('check_update', { id })
    if (requestId !== id) return
    if (answer.status === 'available') {
      release.value = answer
      stage.value = 'available'
      message.value = ''
      return
    }
    message.value = {
      current: '已是最新版本。',
      unpublished: 'GitHub 上暂无正式发布的版本。',
      missing: '新版本尚未提供适用于本设备的安装包。',
    }[answer.status]
  } catch (err) {
    if (requestId !== id) return
    error.value = typeof err === 'string' && err ? err : '检查失败，请检查网络后重试。'
    message.value = ''
  }
  stage.value = 'idle'
}

async function download() {
  const asset = release.value
  if (!asset || stage.value !== 'available') return
  const id = ++requestId
  stage.value = 'downloading'
  received.value = 0
  message.value = error.value = ''
  try {
    const onProgress = new Channel<number>((n) => {
      if (id === requestId && stage.value === 'downloading' && n > received.value) {
        received.value = Math.min(n, asset.size)
      }
    })
    await invoke('download_update', { id, version: asset.version, onProgress })
    if (id !== requestId) return
    stage.value = 'ready'
    message.value = asset.platform === 'android'
      ? '安装包已校验。点击安装后，请在系统中确认。'
      : '安装包已校验。安装将关闭当前窗口并重启帧览。'
  } catch (err) {
    if (id !== requestId) return
    stage.value = 'available'
    error.value = typeof err === 'string' && err ? err : '下载失败，请重试。'
  }
}

function cancel() {
  if (stage.value !== 'checking' && stage.value !== 'downloading') return
  // Invalidate the old channel before the host acknowledges cancellation.
  const id = requestId++
  stage.value = release.value ? 'available' : 'idle'
  message.value = release.value ? '已取消下载。' : '已取消检查。'
  void invoke('cancel_update', { id }).catch(() => {})
}
onBeforeUnmount(cancel)

async function install() {
  if (!release.value || stage.value !== 'ready') return
  stage.value = 'installing'
  error.value = ''
  message.value = '正在准备安装…'
  try {
    const result = await invoke<'permission' | 'installer' | 'restarting'>('install_update', {
      version: release.value.version,
    })
    if (result === 'restarting') {
      stage.value = 'restarting'
      message.value = '正在重启帧览…'
      return
    }
    message.value = result === 'permission'
      ? '请在系统设置中允许帧览安装应用，然后返回这里再次点击「安装更新」。'
      : '请在系统安装界面确认。如已取消，可再次点击「安装更新」。'
  } catch (err) {
    message.value = ''
    error.value = typeof err === 'string' && err ? err : '无法安装更新，请重新检查。'
  }
  stage.value = 'ready'
}
</script>

<template>
  <section class="updates" aria-label="应用更新">
    <header class="group">
      <div>
        <h3>应用更新</h3>
        <span>当前版本 v{{ version }}</span>
      </div>
      <button v-if="stage === 'checking' || stage === 'downloading'" class="magnet-button" @click="cancel">
        <X :size="16" />{{ stage === 'checking' ? '取消检查' : '取消下载' }}
      </button>
      <button v-else-if="stage !== 'installing' && stage !== 'restarting'" class="magnet-button" @click="check">
        <RefreshCw :size="15" />检查更新
      </button>
    </header>
    <p>仅在手动检查和下载时访问项目 GitHub，不发送磁力链接或资源标识。</p>
    <div v-if="release" class="package">
      <strong>新版本 v{{ release.version }}</strong>
      <span>{{ bytes(release.size) }}</span>
      <template v-if="stage === 'downloading'">
        <div class="progress" role="progressbar" aria-label="下载进度" aria-valuemin="0"
          aria-valuemax="100" :aria-valuenow="percent">
          <div class="progress-fill" :style="{ width: percent + '%' }"></div>
        </div>
        <span>{{ percent === 100 ? '正在校验…' : '已下载 ' + bytes(received) }}</span>
        <span>{{ percent }}%</span>
      </template>
    </div>
    <p v-if="message" role="status">{{ message }}</p>
    <p v-if="error" role="alert">{{ error }}</p>
    <button v-if="stage === 'available'" class="magnet-button accent" @click="download">
      <Download :size="16" />下载更新
    </button>
    <button v-if="stage === 'ready'" class="magnet-button accent" @click="install">
      <PackageCheck :size="16" />{{ release?.platform === 'windows' ? '安装并重启' : '安装更新' }}
    </button>
  </section>
</template>

<style scoped>
.updates {
  display: grid;
  gap: 11px;
  padding-bottom: 18px;
  margin-bottom: 18px;
  border-bottom: 1px solid var(--line);
  font-size: 13px;
  overflow-wrap: anywhere;
}
.updates h3 {
  margin-bottom: 2px;
}
.updates p {
  margin: 0;
  line-height: 1.6;
}
.updates span {
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.updates [role="alert"] {
  color: var(--accent);
}
.updates [role="status"] {
  color: var(--soft);
}
.group {
  justify-content: space-between;
  gap: 8px;
}
.package {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 7px;
  border-radius: 9px;
  padding: 11px 13px;
  background: var(--well);
  border: 1px solid var(--line);
}
.package span:nth-child(2),
.package span:last-child {
  text-align: right;
}
.progress {
  grid-column: 1 / -1;
  height: 5px;
}
</style>
