import { useSyncExternalStore } from 'react'
import { translations } from './translations'

const listeners = new Set<() => void>()
const snapshot = () => localStorage.getItem('melo-language') === 'en'
function subscribe(listener: () => void) {
  listeners.add(listener)
  window.addEventListener('storage', listener)
  return () => { listeners.delete(listener); window.removeEventListener('storage', listener) }
}
export function translate(text: string, fallback?: string) {
  return snapshot() ? translations[text] ?? fallback ?? text : text
}
export function useLanguage() {
  const english = useSyncExternalStore(subscribe, snapshot, () => false)
  return { english, t: translate, toggleLanguage: () => {
    localStorage.setItem('melo-language', english ? 'zh-CN' : 'en')
    document.documentElement.lang = english ? 'zh-CN' : 'en'
    listeners.forEach(listener => listener())
  } }
}
