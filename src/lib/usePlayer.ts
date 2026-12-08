import { useEffect, useRef, useState } from 'react'
import * as ipc from './ipc'
import { clampPosition, type PlaybackMemory } from './playbackMemory'

export interface PlayableTrack {
  key: string
  origin?: ipc.PlaybackOrigin
  libraryId?: string
  loved?: boolean
  matchStatus?: string
  title: string
  artist: string
  album?: string
  art: string
  durationMs?: number
  path?: string
  url?: string
}
export interface PlaybackClock { positionMs: number; at: number; playing: boolean; durationMs: number }

export function usePlayer(initial: PlaybackMemory | null = null) {
  const [sleepTimer, setSleepStatus] = useState<(ipc.SleepTimerStatus & { at: number }) | null>(null)
  const timerRevision = useRef(-1)
  const [current, setCurrent] = useState<PlayableTrack | null>(initial?.current || null)
  const [restored, setRestored] = useState(!!initial)
  const [playing, setPlaying] = useState(!initial && !ipc.isDesktop())
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const clock = useRef<PlaybackClock>({ positionMs: initial?.positionMs || 0, at: performance.now(), playing: !initial && !ipc.isDesktop(), durationMs: initial?.current.durationMs ?? 237_000 })
  const intent = useRef(0)
  const loadId = useRef(0)
  const autoPlay = useRef(true)
  const ready = useRef(false)
  const stopped = useRef(false)
  const finished = useRef(false)
  const eventsReady = useRef<Promise<unknown>>(Promise.resolve())
  const onFinished = useRef<() => void>(() => {})
  const onSkip = useRef<(direction: number) => void>(() => {})
  const onCheckpoint = useRef<() => void>(() => {})
  const mediaControl = useRef<(event: ipc.MediaControl) => void>(() => {})
  const mounted = useRef(false)
  const transport = useRef(0)
  const activeTrack = useRef<PlayableTrack | null>(initial?.current || null)
  const resumePosition = useRef(initial?.positionMs || 0)
  const excluded = useRef<number[]>([])
  const sourceId = useRef<number | null>(null)
  const queued = useRef<{ id: number; afterId: number; track: PlayableTrack } | null>(null)
  const retry = useRef<() => void>(() => {})
  const pendingMedia = useRef<ipc.MediaControl[]>([])
  const transitionCommit = useRef(0)
  const tracing = useRef(false)
  const traceSequence = useRef(0)
  function trace(stage: ipc.PlaybackObservation['stage'], eventId: number | null = null, fromId: number | null = null) {
    if (!tracing.current || traceSequence.current >= 512) return
    void ipc.observePlayback({ sequence: ++traceSequence.current, stage, loadId: loadId.current,
      queueId: queued.current?.id ?? null, afterId: queued.current?.afterId ?? null, eventId, fromId,
      intent: intent.current, ready: ready.current, stopped: stopped.current, playing: clock.current.playing }).catch(() => {})
  }
  useEffect(() => {
    trace('commit')
    if (!transitionCommit.current || transitionCommit.current !== loadId.current) return
    transitionCommit.current = 0
    const controls = pendingMedia.current
    pendingMedia.current = []
    // App's current/queue callback refs now belong to the adopted track.
    for (const control of controls) mediaControl.current(control)
  }, [current, playing, loading])

  function anchor(positionMs: number, isPlaying = clock.current.playing) {
    clock.current = { ...clock.current, positionMs, at: performance.now(), playing: isPlaying }
  }
  function position() {
    const value = clock.current
    return Math.min(value.durationMs, value.positionMs + (value.playing ? performance.now() - value.at : 0))
  }
  async function command(action: () => Promise<ipc.PlayerAck>) {
    const operation = ++transport.current
    const trackIntent = intent.current
    try {
      const ack = await action()
      if (!ack.accepted) throw new Error(ack.error || '播放命令未能执行')
    } catch (cause) {
      if (mounted.current && operation === transport.current && trackIntent === intent.current) {
        setError(String(cause)); setPlaying(false); anchor(position(), false)
      }
    }
  }

  useEffect(() => {
    mounted.current = true
    let disposed = false
    let unlisten: (() => void) | null = null
    let unlistenMedia: (() => void) | null = null
    void ipc.observePlayback().then(enabled => { if (!disposed) tracing.current = enabled }).catch(() => {})
    const mediaReady = ipc.onMediaControl(event => { if (!disposed) mediaControl.current(event) })
      .then(dispose => { if (disposed) dispose?.(); else unlistenMedia = dispose })
    const playerReady = ipc.onPlayerEvent(event => {
      if (disposed) return
      if (event.type === 'sleepTimer') {
        if (event.payload.revision < timerRevision.current) return
        timerRevision.current = event.payload.revision
        setSleepStatus({ ...event.payload, at: performance.now() })
        if (event.payload.expired) {
          pendingMedia.current = []
          autoPlay.current = false
          anchor(position(), false); setPlaying(false)
          onCheckpoint.current()
        }
        return
      }
      if (stopped.current) return
      if (event.type === 'transition') {
        const next = queued.current
        if (!next || event.requestId !== next.id || event.payload.fromRequestId !== loadId.current) {
          trace('transitionRejected', event.requestId, event.payload.fromRequestId); return
        }
        trace('transition', event.requestId, event.payload.fromRequestId)
        const adopted = { ...next.track }
        intent.current++; loadId.current = next.id; activeTrack.current = adopted
        transitionCommit.current = next.id
        queued.current = null; excluded.current = []; sourceId.current = null
        ready.current = true; autoPlay.current = true
        finished.current = false
        clock.current = { positionMs: 0, at: performance.now(), playing: true, durationMs: next.track.durationMs || 0 }
        setCurrent(adopted); setPlaying(true); setLoading(false); setError(null)
        return
      }
      if (event.requestId !== loadId.current) return
      if (event.type === 'ready' || event.type === 'playing' || event.type === 'finished' || event.type === 'error') trace(event.type, event.requestId)
      if (event.type === 'ready') {
        const transitioning = ready.current && clock.current.playing
        ready.current = true
        clock.current.durationMs = event.payload.durationMs
        if (transitioning) { setLoading(false); return }
        const resume = clampPosition(resumePosition.current, event.payload.durationMs)
        anchor(resume, false)
        if (resume > 0) {
          const operation = intent.current
          const session = loadId.current
          // Seek is enqueued before Play: no beginning-of-track PCM can leak.
          void (async () => {
            try {
              const ack = await ipc.seek(resume)
              if (!mounted.current || stopped.current || operation !== intent.current || session !== loadId.current) return
              if (!ack.accepted) throw new Error(ack.error || '播放命令未能执行')
              setLoading(false)
              if (autoPlay.current) void command(ipc.play)
            } catch (cause) {
              if (mounted.current && operation === intent.current) { setLoading(false); setError(String(cause)); autoPlay.current = false }
            }
          })()
        } else {
          setLoading(false)
          if (autoPlay.current) void command(ipc.play)
        }
      } else if (event.type === 'positionMs') {
        anchor(event.payload)
      } else if (event.type === 'playing') {
        anchor(position(), event.payload); setPlaying(event.payload)
        if (!event.payload) onCheckpoint.current()
      } else if (event.type === 'finished') {
        if (finished.current) return
        finished.current = true
        anchor(clock.current.durationMs, false); setPlaying(false); onFinished.current()
      } else if (event.type === 'error') {
        if (!ready.current && activeTrack.current?.libraryId && sourceId.current !== null && excluded.current.length < 12) {
          excluded.current.push(sourceId.current); sourceId.current = null; loadId.current = 0; retry.current()
        } else { setLoading(false); setPlaying(false); anchor(position(), false); setError(event.payload) }
      }
    }).then(dispose => { if (disposed) dispose?.(); else unlisten = dispose })
      .catch(cause => { if (!disposed) setError(String(cause)); throw cause })
    eventsReady.current = Promise.all([playerReady, mediaReady])
    if (ipc.isDesktop()) void playerReady.then(() => {
      if (!disposed) return ipc.setSleepTimer(null, true)
    }).catch(() => {})
    // Attach a rejection handler immediately, even before the first selection.
    void eventsReady.current.catch(() => {})
    return () => { disposed = true; mounted.current = false; unlisten?.(); unlistenMedia?.(); intent.current++ }
    // The listener reads refs and never captures the selected track.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  async function select(track: PlayableTrack, fallback = false, startMs = 0) {
    stopped.current = false
    finished.current = false
    pendingMedia.current = []; transitionCommit.current = 0
    queued.current = null
    activeTrack.current = track
    if (!fallback) excluded.current = []
    sourceId.current = null
    const operation = ++intent.current
    if (!fallback) { autoPlay.current = true; resumePosition.current = startMs }
    ready.current = false; loadId.current = 0
    trace('select')
    setCurrent(track); setRestored(false); setError(null); setLoading(ipc.isDesktop()); setPlaying(false)
    clock.current = { positionMs: resumePosition.current, at: performance.now(), durationMs: track.durationMs || 0, playing: false }
    if (!ipc.isDesktop()) { setPlaying(true); anchor(resumePosition.current, true); return }
    try {
      await eventsReady.current
      if (operation !== intent.current) return
      // Stop old PCM/download while a new provider URL is being resolved.
      await ipc.stop()
      if (operation !== intent.current) return
      let context: ipc.PlaybackContext | undefined = track.libraryId ? { trackId: track.libraryId, origin: track.origin || 'playlist' } : undefined
      let source: { path: string } | { url: string; headers: Record<string, string> }
      if (track.libraryId) {
        const response = await ipc.resolveLibraryTrack(track.libraryId, [...excluded.current])
        if (operation !== intent.current) return
        sourceId.current = response.data.sourceId
        if (response.data.path) source = { path: response.data.path }
        else if (response.data.stream) source = { url: response.data.stream.url, headers: response.data.stream.headers }
        else throw new Error('没有找到可播放的音源')
      } else if (track.path) source = { path: track.path }
      else {
        let url = track.url
        if (!url) {
          const response = await ipc.searchYtDlp(`${track.artist} ${track.title}`, 1)
          if (operation !== intent.current) return
          if (response.error) throw new Error(response.error)
          url = response.candidates[0]?.webpageUrl || undefined
        }
        if (!url) throw new Error('没有找到可播放的音源')
        const registered = await ipc.registerPlaybackTrack({ id: null, title: track.title, artist: track.artist, album: track.album || null, durationMs: track.durationMs || null, webpageUrl: url })
        if (operation !== intent.current) return
        context = { trackId: registered.data.id, origin: 'manual' }
        const adopted = { ...track, libraryId: registered.data.id, loved: registered.data.loved, origin: 'manual' as const }
        activeTrack.current = adopted; setCurrent(adopted)
        const response = await ipc.resolveYtDlpAudio(url)
        if (operation !== intent.current) return
        if (response.error || !response.stream) throw new Error(response.error || '音源解析失败')
        source = { url: response.stream.url, headers: response.stream.headers }
      }
      const request = context ? ipc.beginLoad(source, context) : ipc.beginLoad(source)
      loadId.current = request.requestId
      trace('load')
      const ack = await request.result
      if (!ack.accepted) throw new Error(ack.error || '音频加载失败')
    } catch (cause) {
      if (mounted.current && operation === intent.current) { setError(String(cause)); setLoading(false); setPlaying(false) }
    }
  }
  retry.current = () => { if (activeTrack.current) void select(activeTrack.current, true) }
  function queueNext(track: PlayableTrack | null) {
    if (!ipc.isDesktop()) return
    if (!track) {
      const afterId = loadId.current
      queued.current = null
      pendingMedia.current = []
      trace('queue')
      if (ready.current && afterId) void ipc.clearQueueNext(afterId).catch(() => {})
      return
    }
    if (!ready.current || !loadId.current || stopped.current || finished.current) return
    const afterId = loadId.current
    // Clearing before a replacement also fences off a slow SQLite reply for the old candidate.
    queued.current = null
    pendingMedia.current = []
    trace('queue')
    void ipc.clearQueueNext(afterId).catch(() => {})
    if (!track.path && !track.libraryId) return
    const request = ipc.beginQueueNext(afterId, track)
    queued.current = { id: request.requestId, afterId, track }
    trace('queue')
    void request.result.then(ack => {
      if (!ack.accepted && queued.current?.id === request.requestId) { trace('queueRejected', request.requestId); queued.current = null }
    }).catch(() => { if (queued.current?.id === request.requestId) { trace('queueRejected', request.requestId); queued.current = null } })
  }
  function toggle() {
    if (!ipc.isDesktop()) { anchor(position(), !playing); setPlaying(!playing); return }
    if (!current) return
    setError(null)
    if (loading) { autoPlay.current = !autoPlay.current; return }
    if (finished.current) { void select(current); return }
    if (!ready.current) { void select(current, false, position()); return }
    void command(playing ? ipc.pause : ipc.play)
  }
  function seek(positionMs: number) {
    if (!Number.isFinite(positionMs)) return
    positionMs = Math.round(Math.max(0, Math.min(clock.current.durationMs, positionMs)))
    queued.current = null
    pendingMedia.current = []
    trace('seek')
    anchor(positionMs)
    resumePosition.current = positionMs
    finished.current = false
    if (ipc.isDesktop() && ready.current) void command(() => ipc.seek(positionMs))
    onCheckpoint.current()
  }
  mediaControl.current = event => {
    trace('media', event.loadId)
    const next = queued.current
    // The media worker can publish Begin and receive OS input before the
    // separate player:event channel delivers Transition to the WebView.
    if ((next && event.loadId === next.id && next.afterId === loadId.current)
      || (transitionCommit.current !== 0 && event.loadId === transitionCommit.current)) {
      if (pendingMedia.current.length < 8) pendingMedia.current.push(event)
      trace('mediaDeferred', event.loadId)
      return
    }
    if (event.loadId !== loadId.current || !activeTrack.current) return
    if (event.action === 'next' || event.action === 'previous') { onSkip.current(event.action === 'next' ? 1 : -1); return }
    if (event.action === 'seek') { if (ready.current && event.positionMs !== null) seek(event.positionMs); return }
    if (event.action === 'stop') {
      queued.current = null
      pendingMedia.current = []; transitionCommit.current = 0
      stopped.current = true
      autoPlay.current = false; ready.current = false
      anchor(0, false); setPlaying(false); setLoading(false)
      void command(ipc.stop); return
    }
    const desired = event.action === 'toggle' ? (loading ? !autoPlay.current : !clock.current.playing) : event.action === 'play'
    autoPlay.current = desired
    if (loading) return
    if (finished.current) { if (desired) void select(activeTrack.current); return }
    if (!ready.current) { if (desired) void select(activeTrack.current, false, position()); return }
    if (desired !== clock.current.playing) void command(desired ? ipc.play : ipc.pause)
  }
  return { sleepTimer, current, playing, loading, restored, error, clock, select, toggle, seek, onFinished, onSkip, onCheckpoint, queueNext,
    retrySelection: () => { if (activeTrack.current) void select(activeTrack.current, false, position()) } }
}
