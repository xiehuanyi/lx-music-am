import { ref } from 'vue'

/**
 * Pointer-based drag sorting for song rows / playlist entries.
 *
 * Tauri's native drop target (enabled for file & folder import) swallows HTML5
 * drag-and-drop events on Windows, so `draggable` rows never start a drag.
 * Pointer events are independent of that and work in every WebView.
 *
 * While dragging, the row is taken out of the list and a blank slot is placed
 * where it would land. The other rows reflow around that slot (with a small
 * FLIP animation), so the list itself shows the drop position instead of a
 * floating outline. A cloned card follows the pointer as the ghost.
 */
export function useDragSort(enabled: () => boolean, onMove: (from: number, to: number) => void) {
  const from = ref(-1)
  const slot = ref(-1)
  let press:
    | { x: number; y: number; i: number; el: HTMLElement; rect: DOMRect; parent: HTMLElement }
    | null = null
  let ghost: HTMLElement | null = null
  let placeholder: HTMLElement | null = null
  let moved = false
  let grabbed = false
  let draggedUntil = 0
  let grabDx = 0
  let grabDy = 0

  function down(e: PointerEvent, i: number) {
    if (!enabled() || e.button !== 0) return
    const interactive = (e.target as HTMLElement).closest('button, a, input, select, textarea')
    // A playlist entry is itself an <a>; only inner controls should block dragging.
    if (interactive && interactive !== e.currentTarget) return
    const el = e.currentTarget as HTMLElement
    const parent = el.parentElement
    if (!parent) return
    const rect = el.getBoundingClientRect()
    press = { x: e.clientX, y: e.clientY, i, el, rect, parent }
    grabDx = e.clientX - rect.left
    grabDy = e.clientY - rect.top
    moved = false
    grabbed = false
    window.addEventListener('pointermove', move, { passive: false })
    window.addEventListener('pointerup', up)
    window.addEventListener('pointercancel', cancel)
  }

  /** Rows still taking part in the drag (the dragged row is hidden). */
  function rows(): HTMLElement[] {
    if (!press) return []
    return Array.from(press.parent.children).filter(
      (n): n is HTMLElement =>
        n instanceof HTMLElement &&
        n.hasAttribute('data-drag-row') &&
        n !== press!.el &&
        n.offsetParent !== null,
    )
  }

  function startDrag() {
    const p = press!
    grabbed = true
    from.value = p.i
    document.body.classList.add('drag-sorting')
    window.getSelection()?.removeAllRanges()

    const cs = getComputedStyle(p.el)
    const bg = cs.backgroundColor
    const solidBg = bg && bg !== 'transparent' && !/^rgba\([^)]*,\s*0(?:\.0+)?\)$/.test(bg)

    // Ghost card that follows the pointer.
    ghost = p.el.cloneNode(true) as HTMLElement
    ghost.removeAttribute('data-drag-row')
    ghost.removeAttribute('data-drop-list')
    ghost.style.cssText = [
      'position:fixed',
      `left:${p.rect.left}px`,
      `top:${p.rect.top}px`,
      `width:${p.rect.width}px`,
      `height:${p.rect.height}px`,
      'margin:0',
      'padding:0',
      `padding-left:${cs.paddingLeft}`,
      `padding-right:${cs.paddingRight}`,
      'box-sizing:border-box',
      `display:${cs.display}`,
      `align-items:${cs.alignItems}`,
      `grid-template-columns:${cs.gridTemplateColumns}`,
      `column-gap:${cs.columnGap}`,
      `font-size:${cs.fontSize}`,
      `font-weight:${cs.fontWeight}`,
      'pointer-events:none',
      'z-index:9999',
      'opacity:.92',
      `border-radius:${cs.borderRadius}`,
      `background:${solidBg ? bg : 'var(--card, #1c1c1e)'}`,
      `color:${cs.color}`,
      'box-shadow:0 14px 34px rgba(0,0,0,.32)',
      'transition:none',
      'will-change:transform',
    ].join(';')
    document.body.appendChild(ghost)

    // Blank slot inserted into the list flow.
    placeholder = document.createElement('div')
    placeholder.className = 'drag-placeholder'
    placeholder.style.cssText = [
      'display:block',
      'pointer-events:none',
      'box-sizing:border-box',
      `height:${p.rect.height}px`,
      `border-radius:${cs.borderRadius}`,
      'background:rgba(127,127,127,.08)',
      'border:1.5px dashed rgba(127,127,127,.45)',
      `margin-top:${cs.marginTop}`,
      `margin-bottom:${cs.marginBottom}`,
    ].join(';')

    // Take the dragged row out of the flow and put the slot in its place.
    p.el.style.display = 'none'
    p.parent.insertBefore(placeholder, p.el)
    slot.value = p.i
  }

  /** Animate the rows that shift when the slot moves (FLIP). */
  function flip(place: () => void) {
    const p = press
    if (!p) return
    const els: HTMLElement[] = []
    const tops: number[] = []
    const vh = window.innerHeight
    for (const n of Array.from(p.parent.children)) {
      if (!(n instanceof HTMLElement) || !n.hasAttribute('data-drag-row') || n === p.el) continue
      const r = n.getBoundingClientRect()
      // Only rows near the viewport take part in the FLIP measurement.
      if (r.bottom < -120 || r.top > vh + 120) continue
      els.push(n)
      tops.push(r.top)
    }
    // Finish any FLIP animation from the previous step before measuring.
    els.forEach(el => {
      el.classList.remove('drag-anim')
      el.style.transition = ''
      el.style.transform = ''
    })
    place()
    els.forEach((el, idx) => {
      const after = el.getBoundingClientRect().top
      const delta = tops[idx] - after
      if (Math.abs(delta) < 0.5) return
      el.style.transform = `translateY(${delta}px)`
      void el.offsetHeight
      requestAnimationFrame(() => {
        el.classList.add('drag-anim')
        el.style.transform = ''
      })
    })
  }

  function updateSlot(y: number) {
    const p = press!
    if (!placeholder) return
    const list = rows()
    // Insertion point among the rows that remain visible.
    let disp = list.length
    for (let k = 0; k < list.length; k++) {
      const r = list[k].getBoundingClientRect()
      if (y < r.top + r.height / 2) {
        disp = k
        break
      }
    }
    // `to` is an index in the original array (before removing the row).
    const next = disp < list.length ? Number(list[disp].dataset.dragRow) : p.parent.querySelectorAll('[data-drag-row]').length
    if (next === slot.value) return
    slot.value = next
    flip(() => {
      const ref = list[disp] ?? null
      if (ref) p.parent.insertBefore(placeholder!, ref)
      else if (list.length) list[list.length - 1].after(placeholder!)
      else p.parent.appendChild(placeholder!)
    })
  }

  function move(e: PointerEvent) {
    if (!press) return
    if (!grabbed) {
      if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < 5) return
      moved = true
      startDrag()
    }
    if (ghost) {
      ghost.style.left = `${e.clientX - grabDx}px`
      ghost.style.top = `${e.clientY - grabDy}px`
    }
    updateSlot(e.clientY)
    e.preventDefault()
  }

  function restoreRows(p = press) {
    if (p) p.el.style.display = ''
    for (const el of p?.parent.children ?? []) {
      if (el instanceof HTMLElement && el.hasAttribute('data-drag-row')) {
        el.classList.remove('drag-anim')
        el.style.transition = ''
        el.style.transform = ''
      }
    }
  }

  function cleanup(keepOverlay = false) {
    window.removeEventListener('pointermove', move)
    window.removeEventListener('pointerup', up)
    window.removeEventListener('pointercancel', cancel)
    document.body.classList.remove('drag-sorting')
    if (!keepOverlay) {
      ghost?.remove()
      placeholder?.remove()
    }
    ghost = null
    placeholder = null
  }

  function up() {
    const wasMoved = moved
    const to = slot.value
    const idx = from.value
    const p = press
    const g = ghost
    const ph = placeholder
    const ghostRect = g?.getBoundingClientRect()
    const slotRect = ph?.getBoundingClientRect()
    cleanup(true)
    press = null
    moved = false
    grabbed = false
    from.value = -1
    slot.value = -1
    if (!wasMoved || !p) {
      g?.remove()
      ph?.remove()
      restoreRows(p)
      return
    }
    // Swallow the click that follows any real drag — even when the row was
    // dropped back in place. Otherwise that click selects / starts playback.
    draggedUntil = Date.now() + 400
    const block = (ev: Event) => {
      ev.stopPropagation()
      ev.preventDefault()
    }
    window.addEventListener('click', block, { capture: true, once: true })
    setTimeout(() => window.removeEventListener('click', block, true), 450)
    // Fly the ghost into the blank slot, then commit the order. Committing
    // before that would snap the card into place.
    const finish = () => {
      g?.remove()
      ph?.remove()
      restoreRows(p)
      if (idx >= 0 && to >= 0 && to !== idx) onMove(idx, to)
    }
    if (!g || !slotRect || Math.abs(slotRect.top - ghostRect!.top) < 1) {
      finish()
      return
    }
    g.style.transition = 'transform 0.2s cubic-bezier(0.2, 0.7, 0.3, 1)'
    g.style.transform = `translate(${slotRect.left - ghostRect!.left}px, ${slotRect.top - ghostRect!.top}px)`
    setTimeout(finish, 205)
  }

  function cancel() {
    cleanup()
    restoreRows()
    press = null
    moved = false
    grabbed = false
    from.value = -1
    slot.value = -1
  }

  /** True right after a drag; row click handlers should ignore that click. */
  function wasDragged() {
    return Date.now() < draggedUntil
  }

  return { from, slot, down, wasDragged }
}
