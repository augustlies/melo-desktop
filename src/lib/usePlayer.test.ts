import { useEffect } from 'react'
import { act, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as ipc from './ipc'
import { usePlayer, type PlayableTrack } from './usePlayer'
import { usePlaybackMemory } from './usePlaybackMemory'
import { playbackMemoryKey } from './playbackMemory'

vi.mock('./ipc', () => ({
  isDesktop: () => true, setSleepTimer: vi.fn(), observePlayback: vi.fn(),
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
  vi.mocked(ipc.observePlayback).mockResolvedValue(false)
  vi.mocked(ipc.setSleepTimer).mockResolvedValue(ack)
  vi.mocked(ipc.onMediaControl).mockImplementation(async callback => { mediaListener = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.onPlayerEvent).mockImplementation(async callback => { listener = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.registerPlaybackTrack).mockResolvedValue({ requestId: 1, data: { id: 'adopted', title: 'One', artist: 'Artist', album: null, isrc: null, loved: false, durationMs: 10000, matchStatus: 'matched' } })
  vi.mocked(ipc.beginLoad).mockReturnValue({ requestId: 20, result: Promise.resolve(ack) })
  for (const command of [ipc.stop, ipc.play, ipc.pause, ipc.seek, ipc.clearQueueNext]) vi.mocked(command).mockResolvedValue(ack)
})

describe('native playback session', () => {
  it.each(['button', 'OS'] as const)('restarts a completed selection with a new load via %s Play, ignoring duplicate completion', async control => {
    const { result } = renderHook(usePlayer)
    await act(async () => result.current.select(track))
    act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
    await waitFor(() => expect(ipc.play).toHaveBeenCalledOnce())
    act(() => listener({ requestId: 20, type: 'playing', payload: true }))
    const complete = vi.fn()
    result.current.onFinished.current = complete
    act(() => {
      listener({ requestId: 20, type: 'finished' })
      listener({ requestId: 20, type: 'finished' })
    })
    expect(complete).toHaveBeenCalledOnce()
    expect(result.current.playing).toBe(false)
    expect(result.current.clock.current.positionMs).toBe(10000)
    vi.mocked(ipc.beginLoad).mockReturnValue({ requestId: 30, result: Promise.resolve(ack) })
    act(() => {
      if (control === 'button') result.current.toggle()
      else mediaListener({ loadId: 20, action: 'play', positionMs: null })
    })
    await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledTimes(2))
    expect(result.current.clock.current.positionMs).toBe(0)
    expect(ipc.play).toHaveBeenCalledOnce()
    act(() => listener({ requestId: 20, type: 'finished' }))
    expect(complete).toHaveBeenCalledOnce()
    act(() => listener({ requestId: 30, type: 'ready', payload: { durationMs: 10000 } }))
    await waitFor(() => expect(ipc.play).toHaveBeenCalledTimes(2))
  })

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

it('retains a new-session OS Pause that arrives before its gapless transition, without replaying audio', async () => {
  vi.mocked(ipc.beginQueueNext).mockReturnValue({ requestId: 25, result: Promise.resolve(ack) })
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select(track))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => listener({ requestId: 20, type: 'playing', payload: true }))
  const next = { ...track, key: 'two', path: '/music/two.flac' }
  act(() => result.current.queueNext(next))
  act(() => mediaListener({ loadId: 25, action: 'pause', positionMs: null }))
  expect(ipc.pause).not.toHaveBeenCalled() // No command may affect the old session.
  await act(async () => listener({ requestId: 25, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: next.path } }))
  expect(ipc.pause).toHaveBeenCalledOnce()
  act(() => listener({ requestId: 25, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => listener({ requestId: 25, type: 'playing', payload: false }))
  expect(result.current.current?.key).toBe('two')
  expect(result.current.playing).toBe(false)
  expect(ipc.stop).toHaveBeenCalledOnce()
  expect(ipc.beginLoad).toHaveBeenCalledOnce()
  expect(ipc.play).toHaveBeenCalledOnce()
})

it('replays early OS queue controls only after the new selection has committed', async () => {
  vi.mocked(ipc.beginQueueNext).mockReturnValue({ requestId: 25, result: Promise.resolve(ack) })
  const selected: string[] = []
  const { result } = renderHook(() => {
    const player = usePlayer()
    player.onSkip.current = () => { selected.push(player.current!.key) }
    return player
  })
  await act(async () => result.current.select(track))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => result.current.queueNext({ ...track, key: 'two' }))
  act(() => mediaListener({ loadId: 25, action: 'next', positionMs: null }))
  expect(selected).toEqual([])
  act(() => listener({ requestId: 25, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: track.path! } }))
  expect(selected).toEqual(['two'])
})

it('fences deferred controls on queue edits, seek, replacement and stale session identities', async () => {
  let queueId = 24
  vi.mocked(ipc.beginQueueNext).mockImplementation(() => ({ requestId: ++queueId, result: Promise.resolve(ack) }))
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select(track))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  for (const invalidate of [() => result.current.queueNext(null), () => result.current.seek(1000), () => result.current.queueNext({ ...track, key: 'replacement' })]) {
    act(() => result.current.queueNext({ ...track, key: 'removed' }))
    const oldId = queueId
    act(() => mediaListener({ loadId: oldId, action: 'pause', positionMs: null }))
    act(invalidate)
    act(() => listener({ requestId: oldId, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: track.path! } }))
    expect(result.current.current?.key).toBe('one')
  }
  act(() => mediaListener({ loadId: 999, action: 'pause', positionMs: null }))
  expect(ipc.pause).not.toHaveBeenCalled()
  await act(async () => result.current.select({ ...track, key: 'explicit' }))
  act(() => listener({ requestId: queueId, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: track.path! } }))
  expect(result.current.current?.key).toBe('explicit')
  expect(ipc.pause).not.toHaveBeenCalled()
})

it('bounds deferred OS input and waits for React commit even when input follows Transition in the same batch', async () => {
  vi.mocked(ipc.beginQueueNext).mockReturnValue({ requestId: 25, result: Promise.resolve(ack) })
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select(track))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => result.current.queueNext({ ...track, key: 'two' }))
  act(() => {
    listener({ requestId: 25, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: track.path! } })
    for (let i = 0; i < 20; i++) mediaListener({ loadId: 25, action: 'pause', positionMs: null })
    expect(ipc.pause).not.toHaveBeenCalled()
  })
  expect(ipc.pause).toHaveBeenCalledTimes(8)
})

it('expiry cancels a deferred Play and a pause acknowledgement before Ready cannot restart the adopted track', async () => {
  vi.mocked(ipc.beginQueueNext).mockReturnValue({ requestId: 25, result: Promise.resolve(ack) })
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select(track))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => result.current.queueNext({ ...track, key: 'two' }))
  act(() => mediaListener({ loadId: 25, action: 'play', positionMs: null }))
  act(() => listener({ requestId: 99, type: 'sleepTimer', payload: { revision: 1, remainingMs: null, expired: true } }))
  act(() => listener({ requestId: 25, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: track.path! } }))
  expect(ipc.play).toHaveBeenCalledOnce()
  act(() => mediaListener({ loadId: 25, action: 'pause', positionMs: null }))
  act(() => listener({ requestId: 25, type: 'playing', payload: false }))
  await act(async () => listener({ requestId: 25, type: 'ready', payload: { durationMs: 10000 } }))
  expect(ipc.play).toHaveBeenCalledOnce()
  expect(result.current.playing).toBe(false)
})

it('keeps opt-in identity diagnostics bounded and omits positions and music metadata', async () => {
  vi.mocked(ipc.observePlayback).mockResolvedValue(true)
  const { result, unmount } = renderHook(usePlayer)
  await act(async () => result.current.select(track))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  const count = vi.mocked(ipc.observePlayback).mock.calls.length
  for (let i = 0; i < 100; i++) act(() => listener({ requestId: 20, type: 'positionMs', payload: i }))
  expect(ipc.observePlayback).toHaveBeenCalledTimes(count)
  for (let i = 0; i < 600; i++) act(() => mediaListener({ loadId: 999, action: 'pause', positionMs: null }))
  const observations = vi.mocked(ipc.observePlayback).mock.calls.flatMap(([value]) => value ? [value] : [])
  expect(observations).toHaveLength(512)
  expect(observations.at(-1)?.sequence).toBe(512)
  const encoded = JSON.stringify(observations)
  expect(encoded).not.toContain(track.path)
  expect(encoded).not.toContain(track.title)
  expect(encoded).not.toContain('positionMs')
  unmount()
})

it('editing the queue fences delayed preparation and transitions without replacing paused playback', async () => {
  let oldPreparation!: (value: ipc.PlayerAck) => void
  vi.mocked(ipc.beginQueueNext).mockReturnValueOnce({ requestId: 25, result: new Promise(resolve => { oldPreparation = resolve }) })
    .mockReturnValueOnce({ requestId: 35, result: Promise.resolve(ack) })
  const { result } = renderHook(usePlayer)
  await act(async () => result.current.select(track))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => listener({ requestId: 20, type: 'positionMs', payload: 3000 }))
  const loads = vi.mocked(ipc.beginLoad).mock.calls.length
  const stops = vi.mocked(ipc.stop).mock.calls.length
  const plays = vi.mocked(ipc.play).mock.calls.length
  act(() => result.current.queueNext({ ...track, key: 'removed' }))
  act(() => result.current.queueNext(null))
  act(() => result.current.queueNext({ ...track, key: 'replacement' }))
  await act(async () => oldPreparation({ ...ack, accepted: false }))
  act(() => listener({ requestId: 25, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: track.path! } }))
  expect(result.current.current?.key).toBe('one')
  expect(result.current.clock.current.positionMs).toBe(3000)
  expect(result.current.playing).toBe(false)
  expect(ipc.beginLoad).toHaveBeenCalledTimes(loads)
  expect(ipc.stop).toHaveBeenCalledTimes(stops)
  expect(ipc.play).toHaveBeenCalledTimes(plays)
  act(() => listener({ requestId: 35, type: 'transition', payload: { fromRequestId: 20, trackId: null, origin: 'playlist', path: track.path! } }))
  expect(result.current.current?.key).toBe('replacement')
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

it('restores paused without loading, lets offline seek change the resume target, then seeks before playing', async () => {
  const { result } = renderHook(() => usePlayer({ version: 1, current: { ...track, durationMs: 10000 }, queue: [track], positionMs: 3000 }))
  expect(result.current.restored).toBe(true)
  expect(result.current.playing).toBe(false)
  expect(result.current.clock.current.positionMs).toBe(3000)
  expect(ipc.stop).not.toHaveBeenCalled()
  expect(ipc.beginLoad).not.toHaveBeenCalled()
  act(() => result.current.seek(4500))
  expect(ipc.seek).not.toHaveBeenCalled()
  act(() => result.current.toggle())
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledOnce())
  expect(ipc.seek).not.toHaveBeenCalled()
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  expect(ipc.seek).toHaveBeenCalledWith(4500)
  expect(ipc.play).toHaveBeenCalledOnce()
  expect(vi.mocked(ipc.seek).mock.invocationCallOrder[0]).toBeLessThan(vi.mocked(ipc.play).mock.invocationCallOrder[0])
  expect(result.current.restored).toBe(false)
})

it('fences delayed resume seek acknowledgement after a newer selection and keeps pause intent during seek', async () => {
  let finishSeek!: (value: ipc.PlayerAck) => void
  vi.mocked(ipc.seek).mockImplementationOnce(() => new Promise(resolve => { finishSeek = resolve }))
  const { result } = renderHook(() => usePlayer({ version: 1, current: { ...track, durationMs: 10000 }, queue: [], positionMs: 3000 }))
  act(() => result.current.toggle())
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledOnce())
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => result.current.toggle())
  await act(async () => finishSeek(ack))
  expect(ipc.play).not.toHaveBeenCalled()
  act(() => result.current.toggle())
  await waitFor(() => expect(ipc.play).toHaveBeenCalledOnce())

  vi.mocked(ipc.play).mockClear()
  vi.mocked(ipc.seek).mockImplementationOnce(() => new Promise(resolve => { finishSeek = resolve }))
  await act(async () => result.current.select(track, false, 2000))
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  vi.mocked(ipc.beginLoad).mockReturnValue({ requestId: 30, result: Promise.resolve(ack) })
  await act(async () => result.current.select({ ...track, key: 'new' }))
  await act(async () => finishSeek(ack))
  expect(ipc.play).not.toHaveBeenCalled()
  expect(result.current.current?.key).toBe('new')
  expect(result.current.loading).toBe(true)
})

it('keeps resume position across decode fallback and retries failed restore without automatic network loops', async () => {
  vi.mocked(ipc.resolveLibraryTrack).mockResolvedValueOnce({ requestId: 1, data: { sourceId: 7, path: '/old.flac', stream: null } })
    .mockResolvedValue({ requestId: 2, data: { sourceId: 8, path: '/new.flac', stream: null } })
  const saved = { ...track, libraryId: 'logical', durationMs: 10000 }
  const { result } = renderHook(() => usePlayer({ version: 1, current: saved, queue: [], positionMs: 3000 }))
  act(() => result.current.toggle())
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledOnce())
  act(() => listener({ requestId: 20, type: 'error', payload: 'missing old file' }))
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledTimes(2))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  expect(ipc.seek).toHaveBeenLastCalledWith(3000)
  act(() => listener({ requestId: 20, type: 'error', payload: 'output device' }))
  expect(ipc.resolveLibraryTrack).toHaveBeenCalledTimes(2)
  act(() => result.current.retrySelection())
  await waitFor(() => expect(ipc.resolveLibraryTrack).toHaveBeenCalledTimes(3))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 2000 } }))
  expect(result.current.clock.current.positionMs).toBe(0)
  expect(ipc.seek).toHaveBeenCalledTimes(1)
})

it('checkpoints explicit seeks, pauses and pagehide without rendering the playback clock, and clears memory on opt-out', async () => {
  const queue = [{ ...track, durationMs: 10000 }]
  const { result, unmount } = renderHook(() => {
    const player = usePlayer()
    const memory = usePlaybackMemory(player, queue)
    return { player, memory }
  })
  await act(async () => result.current.player.select(queue[0]))
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => result.current.player.seek(3210))
  expect(JSON.parse(localStorage.getItem(playbackMemoryKey)!).positionMs).toBe(3210)
  act(() => listener({ requestId: 20, type: 'positionMs', payload: 4567 }))
  act(() => window.dispatchEvent(new Event('pagehide')))
  expect(JSON.parse(localStorage.getItem(playbackMemoryKey)!).positionMs).toBe(4567)
  act(() => result.current.memory.change(false))
  expect(localStorage.getItem(playbackMemoryKey)).toBeNull()
  act(() => window.dispatchEvent(new Event('pagehide')))
  unmount()
  expect(localStorage.getItem(playbackMemoryKey)).toBeNull()
})

it('refuses Play after a failed resume seek and keeps the target for an explicit retry', async () => {
  vi.mocked(ipc.seek).mockResolvedValueOnce({ ...ack, accepted: false, error: 'seek rejected' })
  const { result, unmount } = renderHook(() => usePlayer({ version: 1, current: { ...track, durationMs: 10000 }, queue: [], positionMs: 3000 }))
  act(() => result.current.toggle())
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledOnce())
  await act(async () => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  expect(result.current.error).toContain('seek rejected')
  expect(result.current.playing).toBe(false)
  expect(ipc.play).not.toHaveBeenCalled()
  let finishSeek!: (value: ipc.PlayerAck) => void
  vi.mocked(ipc.seek).mockImplementationOnce(() => new Promise(resolve => { finishSeek = resolve }))
  act(() => result.current.retrySelection())
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalledTimes(2))
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  expect(ipc.seek).toHaveBeenLastCalledWith(3000)
  unmount()
  await act(async () => finishSeek(ack))
  expect(ipc.play).not.toHaveBeenCalled()
})

it('saves low-frequency clock checkpoints without any React updates', async () => {
  const queue = [{ ...track, durationMs: 10000 }]
  let renders = 0
  vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
  try {
    const { result, unmount } = renderHook(() => {
      renders++
      const player = usePlayer({ version: 1, current: queue[0], queue, positionMs: 2000 })
      usePlaybackMemory(player, queue)
      return player
    })
    await act(async () => {})
    const initialRenders = renders
    result.current.clock.current.positionMs = 5678
    act(() => vi.advanceTimersByTime(5000))
    expect(JSON.parse(localStorage.getItem(playbackMemoryKey)!).positionMs).toBe(5678)
    expect(renders).toBe(initialRenders)
    unmount()
    expect(vi.getTimerCount()).toBe(0)
  } finally { vi.useRealTimers() }
})

it('global sleep expiry fences resolving tracks, Ready, resume seek acknowledgements and stale timer status', async () => {
  let resolved!: (value: ipc.LibraryResponse<ipc.LibrarySource>) => void
  vi.mocked(ipc.resolveLibraryTrack).mockImplementationOnce(() => new Promise(done => { resolved = done }))
  const { result } = renderHook(usePlayer)
  let pending!: Promise<void>
  act(() => { pending = result.current.select({ ...track, libraryId: 'sleeping' }) })
  await waitFor(() => expect(ipc.resolveLibraryTrack).toHaveBeenCalledOnce())
  act(() => listener({ requestId: 999, type: 'sleepTimer', payload: { revision: 3, remainingMs: null, expired: true } }))
  await act(async () => { resolved({ requestId: 1, data: { sourceId: 1, path: '/sleep.flac', stream: null } }); await pending })
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  expect(ipc.play).not.toHaveBeenCalled()
  expect(result.current.loading).toBe(false)
  expect(result.current.sleepTimer?.expired).toBe(true)
  act(() => listener({ requestId: 0, type: 'sleepTimer', payload: { revision: 2, remainingMs: 5000, expired: false } }))
  expect(result.current.sleepTimer?.revision).toBe(3)
  act(() => result.current.toggle())
  await waitFor(() => expect(ipc.play).toHaveBeenCalledOnce())
})

it('sleep expiry during restored Seek prevents its delayed acknowledgement from playing', async () => {
  let sought!: (value: ipc.PlayerAck) => void
  vi.mocked(ipc.seek).mockImplementationOnce(() => new Promise(done => { sought = done }))
  const { result } = renderHook(() => usePlayer({ version: 1, current: track, queue: [track], positionMs: 3000 }))
  act(() => result.current.toggle())
  await waitFor(() => expect(ipc.beginLoad).toHaveBeenCalled())
  act(() => listener({ requestId: 20, type: 'ready', payload: { durationMs: 10000 } }))
  act(() => listener({ requestId: 0, type: 'sleepTimer', payload: { revision: 2, remainingMs: null, expired: true } }))
  await act(async () => sought(ack))
  expect(ipc.play).not.toHaveBeenCalled()
  expect(result.current.clock.current.positionMs).toBe(3000)
})
