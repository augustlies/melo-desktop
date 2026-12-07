import { useEffect, useRef, useState } from 'react'

type Shortcut = 'toggle' | 'back' | 'forward' | 'previous' | 'next' | 'quieter' | 'louder' | 'mute' | 'search' | 'lyrics' | 'queue' | 'help'
export type ShortcutActions = Record<Shortcut, () => void>
const preferenceKey = 'melo-keyboard-shortcuts'
const controls = 'input, textarea, select, button, a[href], summary, audio, video, [role="button"], [role="link"], [role="slider"], [role="textbox"], [role="combobox"], [role="spinbutton"], [role="listbox"], [role="menu"], [role="menuitem"], [role="option"], [role="tab"], [role="tree"], [role="grid"]'
const modifiedKeys: Record<string, Shortcut> = { k: 'search', ArrowLeft: 'previous', ArrowRight: 'next' }
const keys: Record<string, Shortcut> = { ' ': 'toggle', ArrowLeft: 'back', ArrowRight: 'forward', ArrowDown: 'quieter', ArrowUp: 'louder', m: 'mute', l: 'lyrics', q: 'queue' }

function shortcut(event: KeyboardEvent): Shortcut | null {
  if (event.altKey || (event.ctrlKey && event.metaKey)) return null
  if (event.ctrlKey || event.metaKey) {
    if (event.shiftKey) return null
    return modifiedKeys[event.key] ?? null
  }
  if (event.key === '?') return 'help'
  if (event.shiftKey) return null
  return keys[event.key] ?? null
}

/** One window listener; no clock, IPC, or playback ownership. Focused controls
 * keep their native keys. Dialogs also block shortcuts if focus escapes them. */
export function useKeyboardShortcuts(actions: ShortcutActions) {
  const [enabled, setEnabled] = useState(() => {
    try { return localStorage.getItem(preferenceKey) !== 'off' } catch { return true }
  })
  const latest = useRef({ actions, enabled }); latest.current = { actions, enabled }
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (!latest.current.enabled || event.defaultPrevented || event.isComposing || event.keyCode === 229) return
      if (document.querySelector('dialog[open], [role="dialog"][aria-modal="true"]')) return
      if (event.composedPath().some(target => target instanceof Element && (
        target.matches(controls) || target.closest('[contenteditable]:not([contenteditable="false"])')
      ))) return
      const action = shortcut(event)
      if (!action) return
      // Consume held toggles too, so Space cannot scroll the page on repeats.
      event.preventDefault()
      if (event.repeat && !['back', 'forward', 'quieter', 'louder'].includes(action)) return
      latest.current.actions[action]()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  function change(value: boolean) {
    setEnabled(value)
    try { localStorage.setItem(preferenceKey, value ? 'on' : 'off') } catch { /* Session preference still applies. */ }
  }
  return { enabled, change }
}
