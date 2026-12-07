import { useEffect } from 'react'

type Palette = { seed: string; light: string; dark: string; surface: string; accent: string }
const cache = new Map<string, Palette>()

export function useArtworkPalette(source: string, target: HTMLElement | null) {
  useEffect(() => {
    if (!target || !source) return
    let cancelled = false
    let worker: Worker | undefined
    let timeout: ReturnType<typeof setTimeout> | undefined
    const apply = (palette: Palette) => {
      target.style.setProperty('--palette-seed', palette.seed)
      target.style.setProperty('--palette-light', palette.light)
      target.style.setProperty('--palette-dark', palette.dark)
      target.style.setProperty('--palette-surface', palette.surface)
      target.style.setProperty('--palette-accent', palette.accent)
    }
    const cached = cache.get(source)
    if (cached) { apply(cached); return }
    void (async () => {
      try {
        if (typeof Worker === 'undefined') return
        const bitmap = new Image()
        bitmap.crossOrigin = 'anonymous'
        bitmap.src = source
        await bitmap.decode()
        if (cancelled) return
        const canvas = document.createElement('canvas')
        canvas.width = 48; canvas.height = 48
        const context = canvas.getContext('2d', { willReadFrequently: true })
        if (!context) return
        context.drawImage(bitmap, 0, 0, 48, 48)
        const pixels = context.getImageData(0, 0, 48, 48).data
        worker = new Worker(new URL('../workers/palette.worker.ts', import.meta.url), { type: 'module' })
        worker.onmessage = (event: MessageEvent<Palette>) => {
          worker?.terminate(); clearTimeout(timeout)
          if (cancelled) return
          if (cache.size >= 64) cache.delete(cache.keys().next().value!)
          cache.set(source, event.data); apply(event.data)
        }
        worker.onerror = () => { worker?.terminate(); clearTimeout(timeout) }
        timeout = setTimeout(() => worker?.terminate(), 10_000)
        worker.postMessage({ pixels }, [pixels.buffer])
      } catch { /* Keep the neutral palette when artwork cannot be sampled. */ }
    })()
    return () => { cancelled = true; worker?.terminate(); clearTimeout(timeout) }
  }, [source, target])
}
