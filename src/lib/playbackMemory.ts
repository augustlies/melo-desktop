import type { PlayableTrack } from './usePlayer'

export const playbackMemoryKey = 'melo-playback-memory'
export const playbackMemoryPreference = 'melo-remember-playback'
const maxTracks = 2000
const maxBytes = 1024 * 1024
const maxDuration = 24 * 60 * 60 * 1000
export interface PlaybackMemory { version: 1; current: PlayableTrack; queue: PlayableTrack[]; positionMs: number }
const text = (value: unknown, max = 1024): value is string => typeof value === 'string' && value.length > 0 && value.length <= max && !/[\u0000-\u001f]/.test(value)
const duration = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= maxDuration

/** Only durable video page identities survive. Stream URLs/headers never do. */
function pageIdentity(value: unknown): string | undefined {
  if (typeof value !== 'string' || value.length > 4096) return
  try {
    const url = new URL(value)
    if (url.protocol !== 'https:' || url.username || url.password || url.port) return
    if (['www.youtube.com', 'music.youtube.com', 'youtube.com', 'youtu.be'].includes(url.hostname)) {
      const id = url.hostname === 'youtu.be' ? url.pathname.slice(1) : url.pathname === '/watch' ? url.searchParams.get('v') : null
      if (id && /^[A-Za-z0-9_-]{11}$/.test(id)) return `https://music.youtube.com/watch?v=${id}`
    }
    if (['www.bilibili.com', 'bilibili.com'].includes(url.hostname)) {
      const match = /^\/video\/(BV[A-Za-z0-9]{10})\/?$/.exec(url.pathname)
      const part = url.searchParams.get('p')
      if (match && (!part || /^[1-9]\d{0,4}$/.test(part))) return `https://www.bilibili.com/video/${match[1]}${part ? `?p=${part}` : ''}`
    }
  } catch { /* Unknown or ephemeral URLs are not playback identities. */ }
}

function track(value: unknown): PlayableTrack | null {
  if (!value || typeof value !== 'object') return null
  const item = value as Record<string, unknown>
  if (!text(item.title) || !text(item.artist)) return null
  // Library IDs resolve afresh in Rust, including private self-hosted sources.
  const libraryId = text(item.libraryId, 256) ? item.libraryId : undefined
  const path = !libraryId && text(item.path, 4096) && !item.path.includes('://') && /^(\/|[A-Za-z]:[\\/]|\\\\)/.test(item.path) ? item.path : undefined
  const url = !libraryId && !path ? pageIdentity(item.url) : undefined
  if ((item.path || item.url) && !libraryId && !path && !url) return null
  const key = libraryId || (path ? `local:${path}` : url || (text(item.key, 256) && /^[\w-]+$/.test(item.key) ? item.key : null))
  if (!key) return null
  return {
    key, title: item.title, artist: item.artist,
    art: typeof item.art === 'string' && /^art-(sunset|city|ocean|flower)$/.test(item.art) ? item.art : 'art-sunset',
    ...(text(item.album) ? { album: item.album } : {}),
    ...(duration(item.durationMs) ? { durationMs: Math.round(item.durationMs) } : {}),
    ...(libraryId ? { libraryId } : {}), ...(path ? { path } : {}), ...(url ? { url } : {}),
    // A restart starts a fresh history session; it never replays old feedback.
    origin: ['rec_safe', 'rec_explore', 'llm_dj', 'playlist', 'manual'].includes(String(item.origin)) ? item.origin as PlayableTrack['origin'] : 'manual',
  }
}

export function rememberPlaybackEnabled() {
  try { return localStorage.getItem(playbackMemoryPreference) !== 'false' } catch { return true }
}

export function readPlaybackMemory(): PlaybackMemory | null {
  try {
    if (!rememberPlaybackEnabled()) return null
    const raw = localStorage.getItem(playbackMemoryKey)
    if (!raw || raw.length * 2 > maxBytes) return null
    const value = JSON.parse(raw)
    if (value?.version !== 1 || !Array.isArray(value.queue) || value.queue.length > maxTracks || !duration(value.positionMs)) return null
    const current = track(value.current)
    if (!current) return null
    const queue = cleanQueue(value.queue)
    return { version: 1, current, queue, positionMs: clampPosition(value.positionMs, current.durationMs) }
  } catch { return null }
}

function cleanQueue(queue: unknown[]): PlayableTrack[] {
  const seen = new Set<string>()
  return queue.slice(0, maxTracks).flatMap(item => {
    const safe = track(item)
    if (!safe || seen.has(safe.key)) return []
    seen.add(safe.key)
    return [safe]
  })
}

export function clampPosition(positionMs: number, durationMs?: number) {
  if (!duration(positionMs)) return 0
  // At the end, restart this selection instead of immediately auto-skipping.
  return durationMs && positionMs >= durationMs ? 0 : Math.round(positionMs)
}

export function writePlaybackMemory(current: PlayableTrack | null, queue: PlayableTrack[], positionMs: number, durationMs: number) {
  try {
    if (!rememberPlaybackEnabled() || !current) return
    const safe = track({ ...current, durationMs })
    if (!safe) { localStorage.removeItem(playbackMemoryKey); return }
    // Search playback can adopt a library ID while its queue still has the
    // original page key. Persist the adopted identity in both places.
    const snapshot: PlaybackMemory = { version: 1, current: safe, queue: cleanQueue(queue.slice(0, maxTracks).map(item => item.key === current.key ? safe : item)), positionMs: clampPosition(positionMs, durationMs) }
    const raw = JSON.stringify(snapshot)
    if (raw.length * 2 <= maxBytes) localStorage.setItem(playbackMemoryKey, raw)
    else localStorage.removeItem(playbackMemoryKey)
  } catch { /* Quota or unavailable storage must never interrupt music. */ }
}
