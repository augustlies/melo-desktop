import { useEffect, useRef, useState } from 'react'
import { miniPlayerWindow } from './ipc'

/** Presentation only: no player, clock or second WebView. */
export function useMiniPlayer() {
  const [mini, setMini] = useState(false)
  const [pinned, setPinned] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const pending = useRef(false)
  const mounted = useRef(false)
  useEffect(() => { mounted.current = true; return () => { mounted.current = false } }, [])
  async function change(action: 'enter' | 'exit' | 'pin' | 'unpin') {
    if (pending.current) return false
    pending.current = true
    setBusy(true)
    setError(null)
    try {
      const result = await miniPlayerWindow(action)
      if (!mounted.current) return false
      setMini(result.mini)
      setPinned(result.pinned)
      setError(result.error)
      return !result.error
    } catch (cause) {
      if (mounted.current) setError(String(cause))
      return false
    } finally {
      pending.current = false
      if (mounted.current) setBusy(false)
    }
  }
  useEffect(() => {
    document.documentElement.toggleAttribute('data-mini-player', mini)
    return () => document.documentElement.removeAttribute('data-mini-player')
  }, [mini])
  return { mini, pinned, busy, error, change }
}
