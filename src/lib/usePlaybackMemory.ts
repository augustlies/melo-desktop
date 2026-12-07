import { useEffect, useRef, useState } from 'react'
import { playbackMemoryKey, playbackMemoryPreference, rememberPlaybackEnabled, writePlaybackMemory } from './playbackMemory'
import type { PlayableTrack, usePlayer } from './usePlayer'

export function usePlaybackMemory(player: ReturnType<typeof usePlayer>, queue: PlayableTrack[]) {
  const [enabled, setEnabled] = useState(rememberPlaybackEnabled)
  const latest = useRef({ player, queue }); latest.current = { player, queue }
  function save() {
    const { player: active, queue: tracks } = latest.current
    const anchor = active.clock.current
    const position = Math.min(anchor.durationMs, anchor.positionMs + (anchor.playing ? performance.now() - anchor.at : 0))
    writePlaybackMemory(active.current, tracks, position, anchor.durationMs)
  }
  player.onCheckpoint.current = save
  useEffect(() => {
    save()
  }, [enabled, player.current, player.playing, queue])
  useEffect(() => {
    // Five-second checkpoints are independent of React and the word clock.
    const timer = window.setInterval(save, 5000)
    const hide = () => { if (document.visibilityState === 'hidden') save() }
    window.addEventListener('pagehide', save)
    document.addEventListener('visibilitychange', hide)
    return () => { save(); clearInterval(timer); window.removeEventListener('pagehide', save); document.removeEventListener('visibilitychange', hide) }
  }, [])
  return { enabled, change: (value: boolean) => {
    try {
      localStorage.setItem(playbackMemoryPreference, String(value))
      if (!value) localStorage.removeItem(playbackMemoryKey)
    } catch { /* Playback works without browser storage. */ }
    setEnabled(value)
  } }
}
