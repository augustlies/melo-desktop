import { describe, expect, it, vi } from 'vitest'
import { nextInQueue, playbackModeKey, readPlaybackMode, savePlaybackMode } from './playbackOrder'
import type { PlayableTrack } from './usePlayer'

const queue: PlayableTrack[] = ['one', 'two', 'three'].map(key => ({ key, title: key, artist: 'Melo', art: 'art-city' }))
describe('playback order', () => {
  it('stops at the end in order, wraps repeat-all, repeats the exact active identity', () => {
    for (const origin of ['playlist', 'rec_safe'] as const) {
      const last = { ...queue[2], origin }
      expect(nextInQueue(queue, last, 'sequence')).toBeNull()
      expect(nextInQueue(queue, last, 'repeat-all')).toBe(queue[0])
      expect(nextInQueue(queue, last, 'repeat-one')).toBe(last)
    }
    expect(nextInQueue(queue, queue[0], 'sequence')).toBe(queue[1])
    expect(nextInQueue([queue[0]], queue[0], 'sequence')).toBeNull()
    expect(nextInQueue([queue[0]], queue[0], 'repeat-all')).toBe(queue[0])
  })
  it('explicit skips still move under repeat-one and use the latest edited order', () => {
    expect(nextInQueue(queue, queue[0], 'repeat-one', 1, false)).toBe(queue[1])
    expect(nextInQueue(queue, queue[0], 'repeat-one', -1, false)).toBe(queue[2])
    expect(nextInQueue([queue[0], queue[2], queue[1]], queue[0], 'repeat-all')).toBe(queue[2])
    expect(nextInQueue([], queue[0], 'sequence')).toBeNull()
    expect(nextInQueue([queue[1]], queue[0], 'repeat-all')).toBeNull()
    expect(nextInQueue([], queue[0], 'repeat-one')).toBe(queue[0])
  })
  it('persists a small independent preference and rejects malformed storage', () => {
    for (const value of ['sequence', 'repeat-all', 'repeat-one'] as const) {
      savePlaybackMode(value); expect(readPlaybackMode()).toBe(value)
    }
    for (const raw of ['{"mode":"repeat-one"}', 'random', '', 'null']) {
      localStorage.setItem(playbackModeKey, raw); expect(readPlaybackMode()).toBe('sequence')
    }
    const blocked = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('blocked') })
    expect(readPlaybackMode()).toBe('sequence'); blocked.mockRestore()
    const full = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('full') })
    expect(() => savePlaybackMode('repeat-one')).not.toThrow(); full.mockRestore()
  })
})
