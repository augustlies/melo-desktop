import { useEffect, useRef } from 'react'
import { createLens, lensSupported, type LensOptions } from './lens'

const supported = lensSupported()

/**
 * Attaches a size-matched refraction lens to an element. The lens is exposed as
 * the `--lens` custom property; CSS decides whether to use it (glass mode, not
 * scrolling) or fall back to frost (solid / reduced effects / WebKitGTK).
 */
export function useLens<T extends HTMLElement>(options: LensOptions, enabled = true) {
  const ref = useRef<T>(null)
  const { bezel, strength, dispersion } = options
  useEffect(() => {
    const element = ref.current
    if (!element || !enabled || !supported) return
    const lens = createLens()
    let frame = 0
    let last = ''
    const apply = () => {
      frame = 0
      const w = Math.round(element.offsetWidth), h = Math.round(element.offsetHeight)
      const radius = parseFloat(getComputedStyle(element).borderTopLeftRadius) || 0
      const key = `${w}:${h}:${radius}`
      if (key === last) return
      last = key
      if (lens.update(w, h, Math.min(radius, w / 2, h / 2), { bezel, strength, dispersion })) element.style.setProperty('--lens', `url(#${lens.id})`)
      else element.style.removeProperty('--lens')
    }
    const observer = new ResizeObserver(() => { if (!frame) frame = requestAnimationFrame(apply) })
    observer.observe(element)
    apply()
    return () => {
      observer.disconnect(); cancelAnimationFrame(frame)
      element.style.removeProperty('--lens'); lens.dispose()
    }
  }, [enabled, bezel, strength, dispersion])
  return ref
}
