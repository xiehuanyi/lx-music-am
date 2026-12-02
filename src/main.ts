import { createApp } from 'vue'
import '@fontsource-variable/inter'
import './styles/base.css'
import App from './App.vue'
import { router } from './router'
import { nativeLights, platform } from './lib/api'
import { applyTheme, loadSettings } from './stores/settings'
import { loadLibrary } from './stores/library'
import { bindTray, restoreQueue } from './stores/player'
import { refreshUserApi } from './stores/userapi'

applyTheme()
document.documentElement.dataset.platform = platform
// macOS: the window is transparent with a native sidebar material behind the page.
if (nativeLights) document.documentElement.classList.add('vibrancy')
document.addEventListener('contextmenu', e => {
  const t = e.target as HTMLElement
  if (!t.closest('input, textarea, [contenteditable]')) e.preventDefault()
})

Promise.allSettled([loadSettings(), loadLibrary()]).then(() => {
  createApp(App).use(router).mount('#app')
  void restoreQueue()
  void refreshUserApi()
  bindTray()
})
