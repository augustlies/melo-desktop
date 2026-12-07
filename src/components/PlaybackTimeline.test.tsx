import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { PlaybackTimeline } from './PlaybackTimeline'

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

describe('independent playback timeline', () => {
  it('leaves a paused timeline DOM untouched while animation frames continue', () => {
    let callback!: FrameRequestCallback
    vi.stubGlobal('requestAnimationFrame', (next: FrameRequestCallback) => { callback = next; return 1 })
    vi.stubGlobal('cancelAnimationFrame', vi.fn())
    const clock = { current: { positionMs: 2000, at: 0, playing: false, durationMs: 10000 } }
    const { container } = render(<PlaybackTimeline clock={clock} onSeek={vi.fn()} disabled={false} />)
    callback(0)
    const observer = new MutationObserver(() => {})
    observer.observe(container, { subtree: true, childList: true, attributes: true, characterData: true })
    for (let frame = 0; frame < 120; frame++) callback(frame * 16)
    expect(observer.takeRecords()).toHaveLength(0)
    observer.disconnect()
  })
  it('advances DOM without rendering React and commits a drag only on release', () => {
    let callback!: FrameRequestCallback
    let now = 0
    vi.spyOn(performance, 'now').mockImplementation(() => now)
    vi.stubGlobal('requestAnimationFrame', (next: FrameRequestCallback) => { callback = next; return 1 })
    vi.stubGlobal('cancelAnimationFrame', vi.fn())
    const clock = { current: { positionMs: 1000, at: 0, playing: true, durationMs: 10000 } }
    const seek = vi.fn<(value: number) => void>()
    const renders = vi.fn<() => void>()
    function Host() { renders(); return <PlaybackTimeline clock={clock} onSeek={seek} disabled={false} /> }
    render(<Host />)
    for (let i = 0; i < 120; i++) { now = i * 16; callback(now) }
    expect(renders).toHaveBeenCalledTimes(1)
    expect(screen.getByText('0:02')).toBeInTheDocument()
    const input = screen.getByRole('slider', { name: '播放进度' })
    fireEvent.pointerDown(input)
    fireEvent.change(input, { target: { value: '5000' } })
    expect(seek).not.toHaveBeenCalled()
    fireEvent.pointerUp(input)
    expect(seek).toHaveBeenCalledExactlyOnceWith(5000)
    fireEvent.change(input, { target: { value: '6000' } })
    expect(seek).toHaveBeenLastCalledWith(6000)
  })
})
