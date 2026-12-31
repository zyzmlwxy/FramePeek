<script setup lang="ts">
import { computed } from 'vue'
import { ChevronRight, FileText, Film, Image, ListTree } from '@lucide/vue'
import { bytes, kind, type Collection } from './media'

const props = defineProps<{ data: Collection; filter: string; total: string }>()
const emit = defineEmits<{ select: [filter: string] }>()
const groups = computed(() => {
  const types = {
    video: { label: '视频', icon: Film, color: 'var(--blue)', count: 0, size: 0 },
    photo: { label: '图片', icon: Image, color: 'var(--green)', count: 0, size: 0 },
    other: { label: '其他', icon: FileText, color: 'var(--soft)', count: 0, size: 0 },
  }
  for (const file of props.data.files) {
    const group = types[kind(file.path)]
    group.count++
    group.size += file.size
  }
  return types
})
</script>

<template>
  <section class="panel overview" aria-label="目录概览">
    <div class="overview-body">
      <div class="caption"><ListTree :size="18" />目录概览</div>
      <h2>{{ data.name }}</h2>
      <p>共 {{ data.files.length }} 个文件 · {{ total }}</p>
      <div class="breakdown">
        <button
          v-for="(group, key) in groups"
          :key="key"
          :disabled="!group.count"
          :aria-pressed="filter === key"
          @click="emit('select', filter === key ? 'all' : key)"
        >
          <component :is="group.icon" :size="18" :style="{ color: group.color }" />
          {{ group.label }}
          <span>{{ group.count }}</span>
          <strong>{{ bytes(group.size) }}</strong>
          <ChevronRight :size="16" />
        </button>
      </div>
      <p>点击分类筛选文件，或在列表中选择文件查看详情。</p>
    </div>
  </section>
</template>

<style scoped>
.overview {
  height: 100%;
  display: grid;
  place-items: center;
  padding: 34px 30px;
}
.overview-body {
  width: min(100%, 520px);
  min-width: 0;
}
.caption {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--accent);
}
h2 {
  margin: 9px 0 4px;
  font-size: 24px;
  line-height: 1.35;
  max-height: 4.1em;
  overflow: auto;
  overflow-wrap: anywhere;
}
p {
  font-size: 13px;
  color: var(--muted);
}
.breakdown {
  margin: 20px 0 16px;
}
button {
  display: flex;
  width: 100%;
  background: var(--well);
  border: 1px solid var(--line);
  padding: 0 15px;
  height: 50px;
  margin: 8px 0;
  border-radius: 10px;
  gap: 10px;
  font-variant-numeric: tabular-nums;
}
button:enabled:hover {
  background: var(--hover);
}
button[aria-pressed='true'] {
  border-color: var(--accent);
}
button span, button svg:last-child {
  color: var(--muted);
}
button strong {
  margin-left: auto;
  font-weight: 500;
  color: var(--soft);
}
</style>
