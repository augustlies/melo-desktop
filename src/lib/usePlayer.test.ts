import { useEffect } from 'react'
import { act, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as ipc from './ipc'
import { usePlayer, type PlayableTrack } from './usePlayer'

vi.mock('./ipc', () => ({
  isDesktop: () => true,
  clearQueueNext: vi.fn(), beginQueueNext: vi.fn(), onPlayerEvent: vi.fn(), onMediaControl: vi.fn(), beginLoad: vi.fn(), stop: vi.fn(), play: vi.fn(), pause: vi.fn(), seek: vi.fn(),
  searchYtDlp: vi.fn(), resolveYtDlpAudio: vi.fn(), registerPlaybackTrack: vi.fn(), resolveLibraryTrack: vi.fn(),
}))
let listener: Parameters<typeof ipc.onPlayerEvent>[0]
let mediaListener: Parameters<typeof ipc.onMediaControl>[0]
const ack = { requestId: 1, accepted: true, error: null }
const track: PlayableTrack = { key: 'one', path: '/music/one.flac', title: 'One', artist: 'Artist', art: 'art-sunset' }
const stream = { url: 'https://cdn.example/audio', headers: { Referer: 'https://www.bilibili.com/' }, formatId: '251', extension: 'webm', audioCodec: 'opus', durationMs: 10000 }

beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(ipc.onMediaControl).mockImplementation(async callback => { mediaListener = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.onPlayerEvent).mockImplementation(async callback => { listener = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.registerPlaybackTrack).mockResolvedValue({ requestId: 1, data: { id: 'adopted', title: 'One', artist: 'Artist', album: null, isrc: null, loved: false, durationMs: 10000, matchStatus: 'matched' } })
  vi.mocked(ipc.beginLoad).mockReturnValue({ requestId: 20, result: Promise.resolve(ack) })
  for (const command of [ipc.stop, ipc.play, ipc.pause, ipc.seek, ipc.clearQueueNext]) vi.mocked(command).mockResolvedValue(ack)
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
    expect(ipc.beginLoad).toHaveBeenCalledWith({ url: stream.url, headers: stream.headers }, { trackId: 'adopted', origin: 'manual' })
  })
})

it('retries a failed library decode on another source and ignores events from the failed load', async () => {
  vi.mocked(ipc.resolveLibraryTrack).mockResolvedValueOnce({ requestId: 1, data: { sourceId: 7, path: null, stream } })
    .mockResolvedValueOnce({ requestId: 2, data: { sourceId: 8, path: '/backup.flac', stream: null } })
  vi.mocked(ipc.beginLoad).mockReturnValueOnce({ requestId: 20, result: Promise.resolve(ack) })
    .mockReturnValueOnce({ requestId: 30, result: Promise.resolve(ack) })
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select({ ...track, path: undefined, libraryId: 'logical' }))
  act(() => listener({ requestId: 20, type: 'error', payload: 'forced HTTP 403 during media download' }))
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledTimes(2))
  expect(ipc.resolveLibraryTrack).toHaveBeenLastCalledWith('logical', [7])
  expect(ipc.beginLoad).toHaveBeenLastCalledWith({ path: '/backup.flac' }, { trackId: 'logical', origin: 'playlist' })
  act(() => listener({ requestId: 20, type: 'playing', payload: true }))
  expect(result.current.playing).toBe(false)
  act(() => listener({ requestId: 30, type: 'ready', payload: { durationMs: 180000 } }))
  await waitFor(() => expect(ipc.play).toHaveBeenCalledOnce())
  act(() => listener({ requestId: 30, type: 'playing', payload: true }))
  expect(result.current.playing).toBe(true)
  expect(result.current.error).toBeNull()
})

it('keeps a pause request during source fallback and does not retry output-device errors', async () => {
  vi.mocked(ipc.resolveLibraryTrack).mockResolvedValueOnce({ requestId: 1, data: { sourceId: 7, path: '/bad.flac', stream: null } })
    .mockResolvedValueOnce({ requestId: 2, data: { sourceId: 8, path: '/good.flac', stream: null } })
  vi.mocked(ipc.beginLoad).mockReturnValueOnce({ requestId: 20, result: Promise.resolve(ack) })
    .mockReturnValueOnce({ requestId: 30, result: Promise.resolve(ack) })
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select({ ...track, path: undefined, libraryId: 'logical' }))
  act(() => result.current.toggle())
  act(() => listener({ requestId: 20, type: 'error', payload: 'decode failed' }))
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledTimes(2))
  act(() => listener({ requestId: 30, type: 'ready', payload: { durationMs: 180000 } }))
  expect(ipc.play).not.toHaveBeenCalled()
  act(() => result.current.toggle())
  await waitFor(() => expect(ipc.play).toHaveBeenCalledOnce())
  act(() => listener({ requestId: 30, type: 'error', payload: 'no default output device' }))
  expect(result.current.error).toContain('no default output device')
  expect(ipc.resolveLibraryTrack).toHaveBeenCalledTimes(2)
})

it('routes tagged OS transport/queue keys, rejects stale keys, and preserves pause during loading', async () => {
  const { result } = renderHook(usePlayer)
  const skip = vi.fn<(direction: number) => void>()
  result.current.onSkip.current = skip
  await act(async () => result.current.select(track))
  act(() => mediaListener({ loadId: 19, action: 'next', positionMs: null }))
  expect(skip).not.toHaveBeenCalled()
  act(() => mediaListener({ loadId: 20, action: 'pause', positionMs: null }))
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  expect(ipc.play).not.toHaveBeenCalled()
  act(() => mediaListener({ loadId: 20, action: 'play', positionMs: null }))
  await waitFor(() => expect(ipc.play).toHaveBeenCalledOnce())
  act(() => listener({ requestId: 20, type: 'playing', payload: true }))
  act(() => mediaListener({ loadId: 20, action: 'play', positionMs: null }))
  expect(ipc.play).toHaveBeenCalledOnce()
  act(() => mediaListener({ loadId: 20, action: 'toggle', positionMs: null }))
  await waitFor(() => expect(ipc.pause).toHaveBeenCalledOnce())
  act(() => mediaListener({ loadId: 20, action: 'seek', positionMs: 7000 }))
  await waitFor(() => expect(ipc.seek).toHaveBeenCalledWith(7000))
  act(() => mediaListener({ loadId: 20, action: 'next', positionMs: null }))
  act(() => mediaListener({ loadId: 20, action: 'previous', positionMs: null }))
  expect(skip.mock.calls).toEqual([[1], [-1]])
  act(() => mediaListener({ loadId: 20, action: 'stop', positionMs: null }))
  expect(result.current.playing).toBe(false)
  expect(result.current.clock.current.positionMs).toBe(0)
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => listener({ requestId: 20, type: 'playing', payload: true }))
  expect(result.current.playing).toBe(false)
  act(() => mediaListener({ loadId: 20, action: 'play', positionMs: null }))
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledTimes(2))
})

it('adopts a gapless transition only for the staged next ID, without stopping or replaying the stream', async () => {
  vi.mocked(ipc.beginQueueNext).mockReturnValue({ requestId: 25, result: Promise.resolve({ ...ack, requestId: 25 }) })
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select(track))
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => listener({ requestId: 20, type: 'playing', payload: true }))
  const next = { ...track, key: 'two', path: '/music/two.flac' }
  await act(async () => result.current.queueNext(next))
  const plays = vi.mocked(ipc.play).mock.calls.length
  const stops = vi.mocked(ipc.stop).mock.calls.length
  const finished = vi.fn(); result.current.onFinished.current = finished
  act(() => listener({ requestId: 24, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: next.path } }))
  expect(result.current.current?.key).toBe('one')
  act(() => listener({ requestId: 25, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: next.path } }))
  act(() => listener({ requestId: 25, type: 'ready', payload: { durationMs: 12000 } }))
  act(() => listener({ requestId: 25, type: 'positionMs', payload: 20 }))
  expect(result.current.current?.key).toBe('two')
  expect(result.current.playing).toBe(true)
  expect(result.current.clock.current.positionMs).toBe(20)
  expect(result.current.clock.current.durationMs).toBe(12000)
  expect(ipc.play).toHaveBeenCalledTimes(plays)
  expect(ipc.stop).toHaveBeenCalledTimes(stops)
  expect(finished).not.toHaveBeenCalled()
  act(() => listener({ requestId: 20, type: 'error', payload: 'stale old track' }))
  expect(result.current.error).toBeNull()
})

it('cleared queue and a newer selection reject delayed automatic transitions', async () => {
  vi.mocked(ipc.beginQueueNext).mockReturnValue({ requestId: 25, result: Promise.resolve(ack) })
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select(track))
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => result.current.queueNext({ ...track, key: 'two' }))
  act(() => result.current.queueNext(null))
  act(() => listener({ requestId: 25, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: '/music/two.flac' } }))
  expect(result.current.current?.key).toBe('one')
})

it('rearms predecode when a one-track queue loops to the same music identity', async () => {
  vi.mocked(ipc.beginQueueNext).mockReturnValueOnce({ requestId: 25, result: Promise.resolve(ack) })
    .mockReturnValueOnce({ requestId: 35, result: Promise.resolve(ack) })
  const { result } = renderHook(() => {
    const player = usePlayer()
    useEffect(() => { if (player.current && !player.loading) player.queueNext(track) }, [player.current, player.loading])
    return player
  })
  await act(async () => result.current.select(track))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  expect(ipc.beginQueueNext).toHaveBeenCalledTimes(1)
  await act(async () => listener({ requestId: 25, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: track.path! } }))
  expect(result.current.current?.key).toBe('one')
  expect(ipc.beginQueueNext).toHaveBeenCalledTimes(2)
  expect(ipc.beginQueueNext).toHaveBeenLastCalledWith(25, track)
  expect(ipc.beginLoad).toHaveBeenCalledTimes(1)
})
