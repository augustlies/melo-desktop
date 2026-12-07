import { useEffect, useRef, useState } from 'react'
import { isDesktop, setVolume } from './ipc'
import { translate } from './useLanguage'

interface VolumePreference { level: number; muted: boolean; lastAudible: number }
const storageKey = 'melo-volume'
const defaults: VolumePreference = { level: 100, muted: false, lastAudible: 100 }
const valid = (n: unknown): n is number => typeof n === 'number' && Number.isInteger(n) && n >= 0 && n <= 100
function read(): VolumePreference {
  try {
    const value = JSON.parse(localStorage.getItem(storageKey) || 'null') as Partial<VolumePreference> | null
    if (value && valid(value.level) && typeof value.muted === 'boolean') {
      return { level: value.level, muted: value.muted, lastAudible: valid(value.lastAudible) && value.lastAudible > 0 ? value.lastAudible : value.level || 100 }
    }
  } catch { /* A damaged preference must not prevent playback. */ }
  return defaults
}

/** Low-frequency user settings only. Playback/lyric clocks remain independent. */
export function useVolume() {
  const [preference, setPreference] = useState(read)
  const [error, setError] = useState<string | null>(null)
  const [retry, setRetry] = useState(0)
  const delivery = useRef(Promise.resolve())
  useEffect(() => {
    try { localStorage.setItem(storageKey, JSON.stringify(preference)) } catch { /* Playback still works with unavailable browser storage. */ }
    if (!isDesktop()) return
    let cancelled = false
    setError(null)
    // Acknowledgement means enqueued on the engine thread. Serialize writes;
    // skip superseded pending values while a previous IPC is in flight.
    delivery.current = delivery.current.then(async () => {
      if (cancelled) return
      try {
        const ack = await setVolume(preference.level, preference.muted)
        if (!ack.accepted) throw new Error(ack.error || translate('播放命令未能执行'))
      } catch (cause) { if (!cancelled) setError(String(cause)) }
    })
    return () => { cancelled = true }
  }, [preference, retry])
  return {
    level: preference.level,
    silent: preference.muted || preference.level === 0,
    error,
    retry: () => setRetry(value => value + 1),
    change: (level: number) => {
      if (!Number.isFinite(level)) return
      const value = Math.round(Math.max(0, Math.min(100, level)))
      setPreference(previous => ({ level: value, muted: false, lastAudible: value || previous.lastAudible }))
    },
    adjust: (delta: number) => {
      if (!Number.isFinite(delta)) return
      setPreference(previous => {
        const value = Math.round(Math.max(0, Math.min(100, previous.level + delta)))
        return { level: value, muted: false, lastAudible: value || previous.lastAudible }
      })
    },
    toggle: () => setPreference(previous => previous.muted || previous.level === 0
      ? { ...previous, level: previous.level || previous.lastAudible, muted: false }
      : { ...previous, muted: true }),
  }
}
export type VolumeControl = ReturnType<typeof useVolume>
