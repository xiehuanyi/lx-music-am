import { reactive } from 'vue'
import type { MusicInfo } from '../lib/types'

export interface Toast { id: number; text: string; kind: 'info' | 'error' }
export interface MenuItem { label: string; action?: () => void; danger?: boolean; children?: MenuItem[]; disabled?: boolean; divider?: boolean; checked?: boolean }

export const ui = reactive({
  nowPlaying: false,
  sidePanel: null as null | 'queue' | 'lyrics',
  toasts: [] as Toast[],
  menu: null as null | { x: number; y: number; items: MenuItem[] },
  newPlaylist: null as null | { songs: MusicInfo[] },
  confirm: null as null | ConfirmRequest,
  prompt: null as null | PromptRequest,
  importList: false,
  /** The local song whose info dialog is open. */
  editSong: null as MusicInfo | null,
})

export interface ConfirmRequest { message: string; okLabel: string; danger: boolean; resolve: (ok: boolean) => void }
export interface PromptRequest {
  title: string
  placeholder: string
  value: string
  okLabel: string
  resolve: (value: string | null) => void
}

/**
 * In-app replacement for `window.confirm`, which WKWebView (macOS) silently
 * answers with "cancel" because wry does not implement the JS dialog delegate.
 */
export function confirmDialog(message: string, opts: { okLabel?: string; danger?: boolean } = {}): Promise<boolean> {
  ui.confirm?.resolve(false)
  return new Promise(resolve => {
    ui.confirm = {
      message,
      okLabel: opts.okLabel ?? '确定',
      danger: opts.danger ?? false,
      resolve: ok => {
        ui.confirm = null
        resolve(ok)
      },
    }
  })
}

/**
 * In-app replacement for `window.prompt` (also silently unsupported in WKWebView),
 * used for naming playlists. Resolves the trimmed text, or null on cancel.
 */
export function promptDialog(opts: { title: string; value?: string; placeholder?: string; okLabel?: string }): Promise<string | null> {
  ui.prompt?.resolve(null)
  return new Promise(resolve => {
    ui.prompt = {
      title: opts.title,
      placeholder: opts.placeholder ?? '',
      value: opts.value ?? '',
      okLabel: opts.okLabel ?? '确定',
      resolve: value => {
        ui.prompt = null
        resolve(value)
      },
    }
  })
}

let seq = 0
export function toast(text: string, kind: Toast['kind'] = 'info', ms = 2600) {
  const id = ++seq
  ui.toasts.push({ id, text, kind })
  setTimeout(() => {
    const i = ui.toasts.findIndex(t => t.id === id)
    if (i >= 0) ui.toasts.splice(i, 1)
  }, ms)
}

export function openMenu(e: MouseEvent, items: MenuItem[]) {
  e.preventDefault()
  ui.menu = { x: e.clientX, y: e.clientY, items }
}
