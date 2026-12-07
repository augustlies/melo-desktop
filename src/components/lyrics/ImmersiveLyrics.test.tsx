import { Profiler } from 'react'
import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ImmersiveLyrics } from './ImmersiveLyrics'
import type { Lyrics } from '../../lib/ipc'
const lyrics: Lyrics = { provider: 'local', format: 'elrc', lines: [
  { startMs: 1000, endMs: 3000, text: '你好', translation: 'Hello', words: [{ startMs: 1000, endMs: 2000, text: '你' }, { startMs: 2000, endMs: 3000, text: '好' }] },
  { startMs: 4000, endMs: 6000, text: '世界', translation: null, words: [{ startMs: 4000, endMs: 6000, text: '世界' }] },
] }
afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })
describe('independent word clock', () => {
  it('records zero React Profiler updates over 120 word frames, pauses without DOM writes and handles seeks/gaps', () => {
    let callback!: FrameRequestCallback
    const cancel = vi.fn()
    vi.stubGlobal('requestAnimationFrame', (next: FrameRequestCallback) => { callback = next; return 7 })
    vi.stubGlobal('cancelAnimationFrame', cancel)
    const clock = { current: { positionMs: 1000, at: 0, playing: true, durationMs: 10000 } }
    const profiler = vi.fn(), seek = vi.fn()
    const { container, unmount } = render(<Profiler id="lyrics" onRender={profiler}><ImmersiveLyrics lyrics={lyrics} clock={clock} onSeek={seek} reducedMotion /></Profiler>)
    const mountCount = profiler.mock.calls.length
    const words = container.querySelectorAll<HTMLElement>('.lyric-word')
    callback(0)
    for (let i = 1; i <= 120; i++) callback(i * 16)
    expect(profiler).toHaveBeenCalledTimes(mountCount)
    expect(words[0].style.getPropertyValue('--word-progress')).toBe('100.00%')
    expect(words[1].style.getPropertyValue('--word-progress')).toBe('92.00%')
    expect(screen.getByRole('button', { name: '跳转到歌词 你好' }).parentElement).toHaveAttribute('aria-current', 'true')
    clock.current = { ...clock.current, positionMs: 2500, at: 1920, playing: false }
    callback(1920)
    const observer = new MutationObserver(() => {})
    observer.observe(container, { subtree: true, attributes: true, childList: true, characterData: true })
    for (let i = 0; i < 120; i++) callback(2000 + i * 16)
    expect(observer.takeRecords()).toHaveLength(0)
    observer.disconnect()
    clock.current.positionMs = 3500; callback(4000)
    expect(container.querySelector('[aria-current]')).toBeNull()
    clock.current.positionMs = 4500; callback(5000)
    expect(words[2].style.getPropertyValue('--word-progress')).toBe('25.00%')
    clock.current.positionMs = 1500; callback(5100)
    expect(words[0].style.getPropertyValue('--word-progress')).toBe('50.00%')
    expect(words[1].style.getPropertyValue('--word-progress')).toBe('0.00%')
    expect(words[2].style.getPropertyValue('--word-progress')).toBe('0.00%')
    fireEvent.click(screen.getByRole('button', { name: '跳转到歌词 世界' }))
    expect(seek).toHaveBeenCalledExactlyOnceWith(4000)
    unmount(); expect(cancel).toHaveBeenCalledWith(7)
  })
  it('renders provider text safely and never enables seeking plain lyrics', () => {
    vi.stubGlobal('requestAnimationFrame', vi.fn(() => 1)); vi.stubGlobal('cancelAnimationFrame', vi.fn())
    const clock = { current: { positionMs: 0, at: 0, playing: false, durationMs: 10000 } }
    const { container } = render(<ImmersiveLyrics lyrics={{ provider: 'ytm', format: 'plain', lines: [{ startMs: null, endMs: null, text: '<script>untrusted</script>', words: [], translation: null }] }} clock={clock} onSeek={vi.fn()} />)
    expect(screen.getByRole('button', { name: '<script>untrusted</script>' })).toBeDisabled()
    expect(container.querySelector('script')).toBeNull()
  })
})
