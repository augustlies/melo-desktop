import { describe, expect, it, vi } from 'vitest'
import { playbackMemoryKey, playbackMemoryPreference, readPlaybackMemory, writePlaybackMemory } from './playbackMemory'
import type { PlayableTrack } from './usePlayer'

const current: PlayableTrack = { key: 'old-key', libraryId: 'logical', title: 'Original fixture', artist: 'Melo Studio', art: 'art-ocean', durationMs: 45000 }

describe('bounded playback memory', () => {
  it('round-trips ordered identities and position using an allowlist, without resolved URLs, headers or history state', () => {
    const dirty = { ...current, path: '/private/unused', url: 'https://signed.example/audio?token=never-save', headers: { Authorization: 'never-save' }, playing: true, sessionId: 'old-session' }
    writePlaybackMemory(dirty, [dirty, { ...current, key: 'second', libraryId: 'second' }, dirty], 12345.4, 45000)
    const restored = readPlaybackMemory()!
    expect(restored.positionMs).toBe(12345)
    expect(restored.current.key).toBe('logical')
    expect(restored.queue.map(item => item.libraryId)).toEqual(['logical', 'second'])
    expect(localStorage.getItem(playbackMemoryKey)).not.toMatch(/never-save|private|headers|playing|sessionId/)
  })

  it('retains local paths and exact Bilibili part, canonicalizes YouTube, and rejects CDN or URL credentials', () => {
    const entry = (props: Partial<PlayableTrack>) => ({ ...current, key: props.path || props.url || 'no-source', libraryId: undefined, ...props })
    writePlaybackMemory(current, [entry({ path: 'C:\\Music\\original.flac' }), entry({ url: 'https://www.bilibili.com/video/BV1234567890?p=3&tracking=discard' }), entry({ url: 'https://youtu.be/abcdefghijk?tracking=discard' }), entry({ url: 'https://signed.example/audio?token=never-save' }), entry({ url: 'https://user:never-save@www.youtube.com/watch?v=abcdefghijk' }), entry({ path: 'https://server/never-save' }), entry({ key: 'https://signed.example/never-save' })], 0, 45000)
    const queue = readPlaybackMemory()!.queue
    expect(queue).toHaveLength(3)
    expect(queue[0].path).toBe('C:\\Music\\original.flac')
    expect(queue[1].url).toBe('https://www.bilibili.com/video/BV1234567890?p=3')
    expect(queue[2].url).toBe('https://music.youtube.com/watch?v=abcdefghijk')
    expect(localStorage.getItem(playbackMemoryKey)).not.toMatch(/tracking|never-save/)
  })

  it('handles corrupt/unknown/oversized data, invalid clocks, opt-out and unavailable storage', () => {
    for (const raw of ['{', 'null', JSON.stringify({ version: 2 }), ' '.repeat(524289)]) {
      localStorage.setItem(playbackMemoryKey, raw)
      expect(readPlaybackMemory()).toBeNull()
    }
    for (const position of [-1, Infinity, NaN, 86400001]) {
      localStorage.setItem(playbackMemoryKey, JSON.stringify({ version: 1, current, queue: [], positionMs: position }))
      expect(readPlaybackMemory()).toBeNull()
    }
    writePlaybackMemory(current, [], 45000, 45000)
    expect(readPlaybackMemory()!.positionMs).toBe(0)
    localStorage.setItem(playbackMemoryPreference, 'false')
    expect(readPlaybackMemory()).toBeNull()
    const spy = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('unavailable') })
    expect(readPlaybackMemory()).toBeNull()
    expect(() => writePlaybackMemory(current, [], 0, 45000)).not.toThrow()
    spy.mockRestore()
  })

  it('bounds queue count and total storage without keeping a stale snapshot on overflow', () => {
    writePlaybackMemory(current, Array.from({ length: 3000 }, (_, i) => ({ ...current, key: String(i), libraryId: String(i) })), 12000, 45000)
    expect(readPlaybackMemory()!.queue).toHaveLength(2000)
    writePlaybackMemory(current, Array.from({ length: 2000 }, (_, i) => ({ ...current, key: String(i), libraryId: String(i), album: 'x'.repeat(1024) })), 12000, 45000)
    expect(localStorage.getItem(playbackMemoryKey)).toBeNull()
  })

  it('aligns a search result adopted into the library with the original queue identity', () => {
    const result = { ...current, key: 'https://music.youtube.com/watch?v=abcdefghijk', libraryId: undefined, url: 'https://music.youtube.com/watch?v=abcdefghijk' }
    writePlaybackMemory({ ...result, libraryId: 'adopted' }, [result, { ...current, libraryId: 'next' }], 5000, 45000)
    const saved = readPlaybackMemory()!
    expect(saved.current.key).toBe('adopted')
    expect(saved.queue.map(item => item.key)).toEqual(['adopted', 'next'])
  })
})
