import { useEffect, useState } from 'react'

const storageKey = 'melo.appearance'
const reducedEffectsQuery = '(prefers-reduced-motion: reduce), (prefers-reduced-transparency: reduce)'

export function useAppearance() {
  const [colorTheme, setColorTheme] = useState<'dark' | 'light'>(() => {
    try { return localStorage.getItem('melo.colorTheme') === 'light' ? 'light' : 'dark' }
    catch { return 'dark' }
  })
  const [mode, setMode] = useState<'glass' | 'solid'>(() => {
    try {
      return localStorage.getItem(storageKey) === 'solid' ? 'solid' : 'glass'
    } catch {
      return 'glass'
    }
  })
  const [reducedEffects, setReducedEffects] = useState(() => window.matchMedia(reducedEffectsQuery).matches)
  const solid = reducedEffects || mode === 'solid'

  useEffect(() => {
    const media = window.matchMedia(reducedEffectsQuery)
    const update = () => setReducedEffects(media.matches)
    media.addEventListener('change', update)
    update()
    return () => media.removeEventListener('change', update)
  }, [])

  useEffect(() => {
    document.documentElement.dataset.perf = solid ? 'low' : 'normal'
    return () => { delete document.documentElement.dataset.perf }
  }, [solid])

  useEffect(() => {
    document.documentElement.dataset.theme = colorTheme
    document.documentElement.style.colorScheme = colorTheme
    return () => { delete document.documentElement.dataset.theme; document.documentElement.style.removeProperty('color-scheme') }
  }, [colorTheme])

  function selectColorTheme(theme: 'dark' | 'light') {
    setColorTheme(theme)
    try { localStorage.setItem('melo.colorTheme', theme) } catch { /* Keep the in-memory choice. */ }
  }

  function toggleAppearance() {
    const next = mode === 'solid' ? 'glass' : 'solid'
    setMode(next)
    try {
      localStorage.setItem(storageKey, next)
    } catch {
      // The in-memory setting still works when storage is unavailable.
    }
  }

  return { solid, reducedEffects, toggleAppearance, colorTheme, selectColorTheme }
}
