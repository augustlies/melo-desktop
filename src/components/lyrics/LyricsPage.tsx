import { useEffect, useRef, useState, type RefObject } from 'react'
import { isDesktop, lookupLyrics, type LyricsResult } from '../../lib/ipc'
import type { PlayableTrack, PlaybackClock } from '../../lib/usePlayer'
import { useLanguage } from '../../lib/useLanguage'
import { ImmersiveLyrics } from './ImmersiveLyrics'

export function LyricsPage({ track, clock, artwork, onSeek, reducedMotion }: { track: PlayableTrack; clock: RefObject<PlaybackClock>; artwork: string; onSeek: (position: number) => void; reducedMotion: boolean }) {
  const { t } = useLanguage()
  const [result, setResult] = useState<LyricsResult | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const generation = useRef(0)
  const currentId = useRef(track.key); currentId.current = track.key
  const [resolvedKey, setResolvedKey] = useState(track.key)
  async function load(online: boolean) {
    const operation = ++generation.current, key = track.key
    setBusy(true); setError(null)
    try {
      const next = isDesktop() && track.libraryId ? (await lookupLyrics(track.libraryId, online)).data : { lyrics: null, diagnostics: [] }
      if (generation.current === operation && currentId.current === key) { setResult(next); setResolvedKey(key) }
    } catch (cause) { if (generation.current === operation && currentId.current === key) setError(String(cause)) }
    finally { if (generation.current === operation && currentId.current === key) setBusy(false) }
  }
  useEffect(() => {
    setResult(null); setResolvedKey(track.key)
    void load(false)
    return () => { generation.current++ }
    // Only identity changes reload; ticking clocks never enter React state.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [track.key, track.libraryId])
  const lyrics = resolvedKey === track.key ? result?.lyrics : null
  return <section className="lyrics-page">
    <div className="lyrics-album"><img src={artwork} alt="" /><span className="kicker">{t('此刻播放')}</span><h1>{track.title}</h1><p>{track.artist}</p>{track.album && <small>{track.album}</small>}
      <div className="lyrics-source">{lyrics && <span>{lyrics.provider} · {lyrics.format.toUpperCase()}</span>}<button className="text-button" disabled={busy || !isDesktop() || !track.libraryId || !!lyrics} onClick={() => void load(true)}>{t(busy ? '正在寻找歌词…' : '联网寻找歌词')}</button></div>
      <p className="lyrics-hint">{t('先读本地与缓存；联网查找由你开启。点击歌词可跳转。')}</p>
      {error && <p role="alert" className="playback-error">{error}</p>}
      {!!result?.diagnostics.length && <details className="lyrics-diagnostics"><summary>{t('歌词来源详情')}</summary>{result.diagnostics.map((message, i) => <p key={i}>{message}</p>)}</details>}
    </div>
    {lyrics ? <ImmersiveLyrics lyrics={lyrics} clock={clock} onSeek={onSeek} reducedMotion={reducedMotion} /> : <div className="lyrics-empty"><span>♪</span><h2>{t(busy ? '正在寻找歌词…' : '让旋律先说话')}</h2><p>{t(isDesktop() ? '还没有这首歌的歌词。可读取同目录歌词，或开启联网查找。' : '在桌面应用中播放音乐，读取你的歌词。')}</p></div>}
  </section>
}
