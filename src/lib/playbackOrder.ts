import type { PlayableTrack } from './usePlayer'

export type PlaybackMode = 'sequence' | 'repeat-all' | 'repeat-one'
export const playbackModeKey = 'melo-playback-mode'

export function readPlaybackMode(): PlaybackMode {
  try {
    const value = localStorage.getItem(playbackModeKey)
    if (value === 'repeat-all' || value === 'repeat-one') return value
  } catch { /* Storage is optional. */ }
  return 'sequence'
}

export function savePlaybackMode(mode: PlaybackMode) {
  try { localStorage.setItem(playbackModeKey, mode) } catch { /* Keep the in-process preference. */ }
}

/** Explicit skips always move through the queue; repeat-one applies only to completion. */
export function nextInQueue(queue: PlayableTrack[], current: PlayableTrack, mode: PlaybackMode, direction = 1, automatic = true): PlayableTrack | null {
  if (automatic && mode === 'repeat-one') return current
  if (!queue.length) return null
  const index = queue.findIndex(track => track.key === current.key)
  // An unrelated selection must not jump into an old queue on completion.
  if (automatic && index < 0) return null
  const next = index + direction
  if (automatic && mode === 'sequence' && next >= queue.length) return null
  return queue[((next % queue.length) + queue.length) % queue.length]
}
