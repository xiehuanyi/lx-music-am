import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import pkg from './package.json'

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  define: { __APP_VERSION__: JSON.stringify(pkg.version) },
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: '127.0.0.1',
    // VITE_POLL=1 when the machine is out of inotify instances (EMFILE from the watcher).
    watch: {
      ignored: ['**/src-tauri/**', '**/crates/**', '**/target/**', '**/.devdata/**'],
      usePolling: !!process.env.VITE_POLL,
      interval: 300,
    },
  },
  envPrefix: ['VITE_', 'TAURI_ENV_*'],
  build: {
    target: 'safari15',
    sourcemap: false,
  },
})
