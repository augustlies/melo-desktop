import { useLanguage } from '../lib/useLanguage'
import { useEffect, useRef, useState } from 'react'
import { Play, Radio, RefreshCw } from 'lucide-react'
import * as ipc from '../lib/ipc'
import type { PlayableTrack } from '../lib/usePlayer'
import { libraryPlayable } from './LibraryPage'
import { GlassAction } from '../components/glass/GlassSurface'
import { TrackList } from '../components/TrackList'
import './Recommendations.css'

export function Recommendations({ solid, currentKey, onPlay, onLike, onBan, previewTracks }: {
  solid: boolean; currentKey: string; onPlay: (track: PlayableTrack, queue: PlayableTrack[]) => void
  onLike: (track: PlayableTrack) => Promise<void>; onBan: (track: PlayableTrack) => void; previewTracks: PlayableTrack[]
}) {
  const { t, english } = useLanguage()
  const [queue, setQueue] = useState<ipc.RecommendationQueue | null>(null)
  const [online, setOnline] = useState(false)
  const [lastfm, setLastfm] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [context, setContext] = useState('')
  const json = useRef<HTMLTextAreaElement>(null)
  const operation = useRef(0)
  const mounted = useRef(false)
  const pending = useRef(false)
  useEffect(() => {
    mounted.current = true
    return () => { mounted.current = false; operation.current++; if (pending.current) void ipc.cancelRecommendations().catch(() => {}) }
  }, [])
  async function run(action: () => Promise<ipc.LibraryResponse<ipc.RecommendationQueue>>) {
    const id = ++operation.current; pending.current = true; setBusy(true); setError('')
    try {
      const result = await action()
      if (mounted.current && id === operation.current) setQueue(result.data)
    } catch (cause) { if (mounted.current && id === operation.current) setError(String(cause)) }
    finally { if (mounted.current && id === operation.current) { setBusy(false); pending.current = false } }
  }
  async function cancel() {
    operation.current++; setBusy(false); pending.current = false
    await ipc.cancelRecommendations().catch(cause => { if (mounted.current) setError(String(cause)) })
  }
  const tracks = queue?.items.map((item, i) => ({ ...libraryPlayable(item.track, i), origin: `rec_${item.bucket}` as ipc.PlaybackOrigin })) ?? []
  async function ban(track: PlayableTrack) {
    if (!track.libraryId) return
    try {
      await ipc.banRecommendation(track.libraryId)
      onBan(track)
      if (mounted.current) setQueue(previous => previous ? { ...previous, items: previous.items.filter(item => item.track.id !== track.libraryId), notice: '已永久屏蔽这首歌。可换一组重新编排队列。' } : null)
    } catch (cause) { if (mounted.current) setError(String(cause)) }
  }
  async function like(track: PlayableTrack) {
    const id = operation.current
    try {
      await onLike(track)
      if (mounted.current && id === operation.current) setQueue(previous => previous ? { ...previous, items: previous.items.map(item => item.track.id === track.libraryId ? { ...item, track: { ...item.track, loved: !track.loved } } : item) } : null)
    } catch (cause) { if (mounted.current && id === operation.current) setError(String(cause)) }
  }
  async function profile() {
    const id = ++operation.current; setError('')
    try { const result = await ipc.getDjContext(); if (mounted.current && id === operation.current) setContext(JSON.stringify(result.data, null, 2)) }
    catch (cause) { if (mounted.current && id === operation.current) setError(String(cause)) }
  }
  return <section className="section-block recommendations" aria-label={t("每日推荐")}>
    <div className="section-heading"><div><span className="kicker">{t("熟悉的安心，未知的惊喜")}</span><h2>{t("下一首，刚刚好。")}</h2></div><GlassAction solid={solid} icon={<RefreshCw />} disabled={!ipc.isDesktop() || busy} onClick={() => void run(() => ipc.generateRecommendations(online, lastfm))}>{queue ? t('换一组') : t('为我选一组')}</GlassAction></div>
    <p className="rec-intro">{t("七分合拍，三分新鲜。听过的旋律休息 14 天，推荐过的休息 7 天。")}</p>
    <div className="rec-options"><label><input type="checkbox" checked={online} onChange={event => setOnline(event.target.checked)} disabled={busy || !ipc.isDesktop()} /><Radio size={16} />{t("从 ListenBrainz 发现新歌")}</label><label><input type="checkbox" checked={lastfm} onChange={event => setLastfm(event.target.checked)} disabled={busy || !ipc.isDesktop()} />{t("Last.fm Pro 增强")}</label></div>
    <p className="library-hint">{t("默认从本地红心与未听曲目挑选。联网发现需先在「账号」保存免费的 ListenBrainz User Token；Last.fm 为自备 Key 的可选增强。")}</p>
    {busy && <p role="status" className="library-hint">{t("正在寻找合拍的旋律…")} <button onClick={() => void cancel()}>{t("取消")}</button></p>}
    {error && <p role="alert" className="playback-error">{error}</p>}
    {queue && <p role="status" className="rec-notice">{t(queue.notice)}</p>}
    {!!tracks.length && <><div className="rec-queue-heading"><span>{english ? 'Mix ' : '本组 '}{tracks.length}{english ? ' tracks · Familiar ' : ' 首 · 稳妥 '}{queue!.items.filter(item => item.bucket === 'safe').length} / {english ? 'Discovery' : '探索'} {queue!.items.filter(item => item.bucket === 'explore').length}</span><GlassAction solid={solid} icon={<Play />} onClick={() => onPlay(tracks[0], tracks)}>{t("听这一组")}</GlassAction></div><TrackList tracks={tracks} currentKey={currentKey} liked={false} onLike={track => void like(track)} onSelect={track => onPlay(track, tracks)} onBan={track => void ban(track)} /></>}
    {!queue && <div className="rec-empty"><Radio size={27} /><p>{ipc.isDesktop() ? t('让你的收藏，带路去下一首。') : t('推荐在桌面应用中生成。当前只展示界面预览。')}</p><small>{t("不同艺人轮流登场，不喜欢的歌可以永久屏蔽。")}</small></div>}
    {!ipc.isDesktop() && <TrackList tracks={previewTracks} currentKey={currentKey} liked={false} onLike={track => void like(track)} onSelect={track => onPlay(track, previewTracks)} />}
    <details className="dj-handoff"><summary>{t("心情点歌 · 可选 JSON 接口")}</summary><p>{t("可把本地品味画像和格式模板交给你选择的模型，再粘贴它的 JSON 曲单。仅已有可播放曲目可入选，仍遵循冷却、屏蔽与编排规则。")}</p><GlassAction solid={solid} disabled={!ipc.isDesktop() || busy} onClick={() => void profile()}>{t("生成画像与格式模板")}</GlassAction>{context && <textarea aria-label={t("DJ 品味画像与 JSON Schema")} readOnly value={context} rows={6} />}<form onSubmit={event => { event.preventDefault(); const text = json.current?.value || ''; if (json.current) json.current.value = ''; void run(() => ipc.importDjJson(text)) }}><label htmlFor="dj-json">{t("DJ JSON 曲单")}</label><textarea id="dj-json" ref={json} rows={4} placeholder={'{"tracks":[{"title":"…","artist":"…","album":null,"reason":"…","vibe_tags":[]}]}'} disabled={!ipc.isDesktop() || busy} /><GlassAction solid={solid} type="submit" disabled={!ipc.isDesktop() || busy}>{t("筛选并编排")}</GlassAction></form></details>
  </section>
}
