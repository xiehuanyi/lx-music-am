export function fmtTime(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) sec = 0
  const m = Math.floor(sec / 60)
  const s = Math.floor(sec % 60)
  return `${m}:${String(s).padStart(2, '0')}`
}

/** "04:29" -> 269 */
export function parseInterval(i: string | null | undefined): number {
  if (!i) return 0
  return i.split(':').reduce((acc, p) => acc * 60 + (Number(p) || 0), 0)
}

/** Stable pleasant gradient for things without artwork. */
export function hashGradient(seed: string): string {
  let h = 0
  for (let i = 0; i < seed.length; i++) h = (h * 31 + seed.charCodeAt(i)) >>> 0
  const a = h % 360
  const b = (a + 40 + (h >> 9) % 60) % 360
  return `linear-gradient(135deg, hsl(${a} 72% 58%), hsl(${b} 70% 42%))`
}

export function debounce<A extends unknown[]>(fn: (...a: A) => void, ms: number) {
  let t: ReturnType<typeof setTimeout> | undefined
  return (...a: A) => {
    clearTimeout(t)
    t = setTimeout(() => fn(...a), ms)
  }
}

export function uid(): string {
  return Date.now().toString(36) + Math.random().toString(36).slice(2, 8)
}
