/** Colour helpers for artwork-driven backgrounds. */
export interface Palette { colors: [number, number, number][]; dark: boolean }

const cache = new Map<string, Promise<Palette>>()

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const im = new Image()
    im.crossOrigin = 'anonymous'
    im.onload = () => resolve(im)
    im.onerror = reject
    im.src = src
  })
}

/** A few distinct, reasonably saturated colours from an image. */
export function palette(src: string): Promise<Palette> {
  const hit = cache.get(src)
  if (hit) return hit
  const p = loadImage(src).then(im => {
    const c = document.createElement('canvas')
    c.width = c.height = 24
    const ctx = c.getContext('2d', { willReadFrequently: true })!
    ctx.drawImage(im, 0, 0, 24, 24)
    const d = ctx.getImageData(0, 0, 24, 24).data
    const buckets = new Map<string, { r: number; g: number; b: number; n: number; s: number }>()
    let lum = 0
    for (let i = 0; i < d.length; i += 4) {
      const r = d[i], g = d[i + 1], b = d[i + 2]
      lum += 0.2126 * r + 0.7152 * g + 0.0722 * b
      const key = `${r >> 5},${g >> 5},${b >> 5}`
      const mx = Math.max(r, g, b), mn = Math.min(r, g, b)
      const s = mx ? (mx - mn) / mx : 0
      const e = buckets.get(key) ?? { r: 0, g: 0, b: 0, n: 0, s: 0 }
      e.r += r; e.g += g; e.b += b; e.n++; e.s += s
      buckets.set(key, e)
    }
    const ranked = [...buckets.values()]
      .map(e => ({ c: [e.r / e.n, e.g / e.n, e.b / e.n] as [number, number, number], score: e.n * (0.35 + e.s / e.n) }))
      .sort((a, b) => b.score - a.score)
    const picked: [number, number, number][] = []
    for (const r of ranked) {
      if (picked.every(p => Math.hypot(p[0] - r.c[0], p[1] - r.c[1], p[2] - r.c[2]) > 60)) picked.push(r.c)
      if (picked.length === 4) break
    }
    while (picked.length < 4) picked.push(picked[0] ?? [90, 90, 110])
    return { colors: picked, dark: lum / (d.length / 4) < 140 }
  })
  p.catch(() => cache.delete(src))
  cache.set(src, p)
  return p
}

/** Draws a very soft, low-res version of the artwork (cheap "blur" by down/up sampling). */
export async function softArtwork(src: string, size = 48): Promise<HTMLCanvasElement> {
  const im = await loadImage(src)
  const tiny = document.createElement('canvas')
  tiny.width = tiny.height = 6
  const t = tiny.getContext('2d')!
  t.imageSmoothingQuality = 'high'
  t.drawImage(im, 0, 0, 6, 6)
  const out = document.createElement('canvas')
  out.width = out.height = size
  const o = out.getContext('2d')!
  o.imageSmoothingEnabled = true
  o.imageSmoothingQuality = 'high'
  o.drawImage(tiny, 0, 0, size, size)
  return out
}

export const rgb = (c: [number, number, number], a = 1) => `rgba(${c[0] | 0}, ${c[1] | 0}, ${c[2] | 0}, ${a})`
