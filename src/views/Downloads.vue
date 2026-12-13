<script setup lang="ts">
import { computed } from 'vue'
import { api } from '../lib/api'
import { QUALITY_NAMES, SOURCE_NAMES } from '../lib/types'
import type { DownloadTask } from '../lib/types'
import { activeDownloads, clearDownloads, downloadState, openDownloadFolder, refreshDownloads } from '../stores/download'
import { toast } from '../stores/ui'
import Icon from '../components/Icon.vue'

const tasks = computed(() => downloadState.tasks)
const running = computed(() => activeDownloads())

const stateText: Record<DownloadTask['state'], string> = {
  waiting: '排队中',
  running: '下载中',
  done: '已完成',
  error: '下载失败',
  skipped: '已存在，跳过',
}

function percent(t: DownloadTask) {
  if (t.state !== 'running' || !t.total) return 0
  return Math.min(100, Math.round((t.done / t.total) * 100))
}
function sizeText(bytes: number) {
  if (!bytes) return ''
  const mb = bytes / 1024 / 1024
  return mb >= 1 ? `${mb.toFixed(1)} MB` : `${(bytes / 1024).toFixed(0)} KB`
}
async function reveal(t: DownloadTask) {
  if (!t.path) return
  try {
    await api.openPath(t.path, true)
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 4000)
  }
}
</script>

<template>
  <div class="page">
    <div class="head">
      <h1 class="page-title">下载管理</h1>
      <div class="actions">
        <button class="pill-btn small ghost" @click="openDownloadFolder()"><Icon name="folder" :size="14" />下载文件夹</button>
        <button class="pill-btn small ghost" :disabled="running > 0" @click="refreshDownloads()"><Icon name="repeat" :size="14" />刷新</button>
        <button class="pill-btn small ghost" :disabled="!tasks.length" @click="clearDownloads()"><Icon name="trash" :size="14" />清除记录</button>
      </div>
    </div>

    <div v-if="!tasks.length" class="empty">
      <Icon name="download" :size="34" />
      <p>还没有下载任务</p>
      <p class="muted">在歌曲右键菜单或歌单里选择「下载」，文件会保存到设置里的下载文件夹。</p>
    </div>
    <div v-else class="list">
      <div v-for="t in tasks" :key="t.id" class="task" :class="t.state">
        <div class="meta">
          <div class="title">
            <span class="name">{{ t.name }}</span>
            <span v-if="t.singer" class="muted"> · {{ t.singer }}</span>
          </div>
          <div class="sub">
            <span class="tag">{{ SOURCE_NAMES[t.source] }}</span>
            <span class="tag">{{ QUALITY_NAMES[t.quality] }}</span>
            <span class="state">{{ stateText[t.state] }}</span>
            <span v-if="t.state === 'running' && t.total" class="muted">{{ sizeText(t.done) }} / {{ sizeText(t.total) }}</span>
          </div>
          <div v-if="t.error" class="error">{{ t.error }}</div>
        </div>
        <div v-if="t.state === 'running'" class="bar"><span :style="{ width: `${percent(t)}%` }" /></div>
        <button v-if="t.state === 'done' && t.path" class="reveal" title="在文件夹中显示" @click="reveal(t)">
          <Icon name="folder" :size="15" />
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin: 0 0 18px;
}
.head .page-title {
  margin: 0;
}
.actions {
  display: flex;
  gap: 8px;
}
.empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 64px 20px;
  color: var(--text-3);
  text-align: center;
}
.empty p {
  margin: 0;
}
.list {
  border-radius: 10px;
  background: var(--row-alt);
  box-shadow: inset 0 0 0 1px var(--sep);
  overflow: hidden;
}
.task {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 14px;
  position: relative;
}
.task + .task {
  border-top: 1px solid var(--sep);
}
.meta {
  flex: 1;
  min-width: 0;
}
.title {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.name {
  font-weight: 600;
}
.sub {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 3px;
  font-size: 12px;
  color: var(--text-2);
}
.tag {
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--fill);
  font-size: 11px;
}
.state {
  font-size: 12px;
}
.task.done .state {
  color: #1f9d48;
}
.task.error .state {
  color: #e5383b;
}
.error {
  margin-top: 4px;
  font-size: 12px;
  color: #e5383b;
  user-select: text;
}
.bar {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 2px;
  background: var(--fill);
}
.bar span {
  display: block;
  height: 100%;
  background: var(--accent);
  transition: width 0.4s ease;
}
.reveal {
  width: 30px;
  height: 30px;
  border-radius: 6px;
  display: grid;
  place-items: center;
  color: var(--text-2);
}
.reveal:hover {
  background: var(--fill);
}
</style>
