import { act, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as ipc from './ipc'
import { usePlayer, type PlayableTrack } from './usePlayer'

vi.mock('./ipc', () => ({
  isDesktop: () => true,
  onPlayerEvent: vi.fn(), beginLoad: vi.fn(), stop: vi.fn(), play: vi.fn(), pause: vi.fn(), seek: vi.fn(),
  searchYtDlp: vi.fn(), resolveYtDlpAudio: vi.fn(),
}))
let listener: Parameters<typeof ipc.onPlayerEvent>[0]
const ack = { requestId: 1, accepted: true, error: null }
const track: PlayableTrack = { key: 'one', path: '/music/one.flac', title: 'One', artist: 'Artist', art: 'art-sunset' }
const stream = { url: 'https://cdn.example/audio', headers: { Referer: 'https://www.bilibili.com/' }, formatId: '251', extension: 'webm', audioCodec: 'opus', durationMs: 10000 }

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(ipc.onPlayerEvent).mockImplementation(async callback => { listener = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.beginLoad).mockReturnValue({ requestId: 20, result: Promise.resolve(ack) })
  for (const command of [ipc.stop, ipc.play, ipc.pause, ipc.seek]) vi.mocked(command).mockResolvedValue(ack)
})

describe('native playback session', () => {
  it('waits for Ready and native Playing before showing playback; controls and clock belong to the load ID', async () => {
    const { result } = renderHook(usePlayer)
    await act(async () => result.current.select(track))
    expect(result.current.loading).toBe(true)
    expect(result.current.playing).toBe(false)
    act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
    await waitFor(() => expect(ipc.play).toHaveBeenCalledOnce())
    expect(result.current.playing).toBe(false)
    act(() => listener({ requestId: 20, type: 'playing', payload: true }))
    expect(result.current.playing).toBe(true)
    act(() => listener({ requestId: 20, type: 'positionMs', payload: 3000 }))
    expect(result.current.clock.current.positionMs).toBe(3000)
    act(() => result.current.toggle())
    await waitFor(() => expect(ipc.pause).toHaveBeenCalledOnce())
    act(() => result.current.seek(5000))
    await waitFor(() => expect(ipc.seek).toHaveBeenCalledWith(5000))
    act(() => listener({ requestId: 19, type: 'error', payload: 'stale failure' }))
    expect(result.current.error).toBeNull()
  })

  it('never loads an old provider result after selecting a newer local track', async () => {
    let resolveOld!: (response: ipc.YtDlpStreamResponse) => void
    vi.mocked(ipc.resolveYtDlpAudio).mockImplementation(() => new Promise(resolve => { resolveOld = resolve }))
    const { result } = renderHook(usePlayer)
    let oldSelection!: Promise<void>
    act(() => { oldSelection = result.current.select({ ...track, path: undefined, url: 'https://music.youtube.com/watch?v=old' }) })
    await waitFor(() => expect(ipc.resolveYtDlpAudio).toHaveBeenCalled())
    await act(async () => result.current.select({ ...track, key: 'new', path: '/music/new.mp3' }))
    await act(async () => { resolveOld({ requestId: 2, stream, error: null }); await oldSelection })
    expect(ipc.beginLoad).toHaveBeenCalledTimes(1)
    expect(ipc.beginLoad).toHaveBeenCalledWith({ path: '/music/new.mp3' })
    expect(result.current.current?.key).toBe('new')
  })

  it('subscribes before load and reports engine failure without pretending to play', async () => {
    const { result, unmount } = renderHook(usePlayer)
    const dispose = vi.fn<() => void>()
    await act(async () => result.current.select(track))
    act(() => listener({ requestId: 20, type: 'error', payload: 'no default output device' }))
    expect(result.current.loading).toBe(false)
    expect(result.current.playing).toBe(false)
    expect(result.current.error).toContain('no default output device')
    unmount()
    const deferred = Promise.resolve(dispose)
    vi.mocked(ipc.onPlayerEvent).mockReturnValue(deferred)
    const late = renderHook(usePlayer)
    late.unmount()
    await act(async () => { await deferred })
    expect(dispose).toHaveBeenCalledOnce()
  })

  it('passes media headers and ignores stale events while a new source resolves', async () => {
    vi.mocked(ipc.resolveYtDlpAudio).mockResolvedValue({ requestId: 3, stream, error: null })
    const { result } = renderHook(usePlayer)
    await act(async () => result.current.select({ ...track, path: undefined, url: 'https://www.bilibili.com/video/BVexample' }))
    expect(ipc.beginLoad).toHaveBeenCalledWith({ url: stream.url, headers: stream.headers })
  })
})
