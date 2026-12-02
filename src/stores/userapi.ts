import { computed, reactive } from 'vue'
import { api } from '../lib/api'
import type { UserApiInfo, UserApiStatus } from '../lib/types'

export const userApiState = reactive({
  list: [] as UserApiInfo[],
  status: { activeId: null, status: 'none', message: null, sources: null, alert: null, logs: [], scripts: [] } as UserApiStatus,
})

export const userApiLabel = computed(() => {
  const s = userApiState.status
  const name = userApiState.list.find(a => a.id === s.activeId)?.name
  const standby = (s.scripts ?? []).filter(x => x.id !== s.activeId && x.status === 'ok').length
  switch (s.status) {
    case 'ok':
      return standby ? `自定义源「${name ?? ''}」可用，${standby} 个备用` : `自定义源「${name ?? ''}」可用`
    case 'loading':
      return '自定义源加载中'
    case 'error':
      return `自定义源出错：${s.message ?? ''}`
    default:
      return '未启用自定义源，无法播放'
  }
})

let timer: ReturnType<typeof setTimeout> | undefined
export async function refreshUserApi() {
  try {
    const [list, status] = await Promise.all([api.userApiList(), api.userApiStatus()])
    userApiState.list = list
    userApiState.status = status
    clearTimeout(timer)
    if (status.status === 'loading') timer = setTimeout(refreshUserApi, 700)
  } catch (e) {
    console.warn('userapi', e)
  }
}
