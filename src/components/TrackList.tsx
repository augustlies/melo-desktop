import { useLanguage } from '../lib/useLanguage'
import { useEffect, useRef, type CSSProperties } from 'react'
import { useVirtualizer } from '@tanstack/react-virtual'
import { AudioLines, Heart, Ban } from 'lucide-react'
import type { PlayableTrack } from '../lib/usePlayer'
import { formatTime } from './PlaybackTimeline'

export function TrackList({ tracks, currentKey, liked, onSelect, onLike, onBan, selectable = false, selectedKeys, onToggleSelect, likeDisabled = false }: {
  tracks: PlayableTrack[]; currentKey: string; liked: boolean; onSelect: (track: PlayableTrack) => void; onLike: (track: PlayableTrack) => void; onBan?: (track: PlayableTrack) => void
  selectable?: boolean; selectedKeys?: ReadonlySet<string>; onToggleSelect?: (track: PlayableTrack) => void
  likeDisabled?: boolean
}) {
  const { t } = useLanguage()
  const scroll = useRef<HTMLDivElement>(null)
  const large = tracks.length > 50
  const virtual = useVirtualizer({ count: tracks.length, getItemKey: index => tracks[index].key, getScrollElement: () => scroll.current, estimateSize: () => 63, overscan: 6, enabled: large })
  useEffect(() => { if (scroll.current) scroll.current.scrollTop = 0 }, [tracks.length])
  const items = large ? virtual.getVirtualItems().map(item => ({ track: tracks[item.index], offset: item.start })) : tracks.map(track => ({ track, offset: undefined }))
  function row(track: PlayableTrack, offset?: number) {
    return <div className={`track-row ${track.key === currentKey ? 'current' : ''} ${selectedKeys?.has(track.key) ? 'selected' : ''}`} style={offset === undefined ? undefined : { position: 'absolute', top: 0, left: 0, width: '100%', transform: `translateY(${offset}px)` } as CSSProperties} key={track.key} role="group" aria-label={`${track.title} - ${track.artist}`} tabIndex={0} onClick={() => onSelect(track)} onKeyDown={event => { if ((event.key === 'Enter' || event.key === ' ') && event.target === event.currentTarget) { event.preventDefault(); onSelect(track) } }}>
      {selectable && <input className="track-select" type="checkbox" disabled={!selectedKeys?.has(track.key) && (selectedKeys?.size ?? 0) >= 2000} aria-label={t(`选择 ${track.title}`, `Select ${track.title}`)} checked={selectedKeys?.has(track.key) ?? false} onChange={() => onToggleSelect?.(track)} onClick={event => event.stopPropagation()} />}
      <span className={`cover track-cover ${track.art}`}>{track.key === currentKey && <AudioLines size={15} />}</span><span className="track-title"><strong>{track.title}</strong><small>{track.artist}</small></span><span className="track-album">{track.album}</span><button className={`like-button ${(track.loved ?? (track.key === currentKey && liked)) ? 'liked' : ''}`} aria-label={t("喜欢")} disabled={likeDisabled} onClick={event => { event.stopPropagation(); onLike(track) }}><Heart size={16} fill={(track.loved ?? (track.key === currentKey && liked)) ? 'currentColor' : 'none'} /></button>{onBan && <button className="like-button ban-button" aria-label={t(`不再推荐 ${track.title}`, `Hide ${track.title}`)} title={t("永久屏蔽这首歌")} onClick={event => { event.stopPropagation(); onBan(track) }}><Ban size={14} /></button>}<span className="track-time">{track.durationMs ? formatTime(track.durationMs) : '—'}</span>
    </div>
  }
  return <div ref={scroll} tabIndex={large ? 0 : undefined} aria-label={large ? t('曲目列表', 'Track list') : undefined} className={`track-list ${large ? 'virtual-track-list' : ''}`} onKeyDown={event => {
    if (large && event.target === event.currentTarget && (event.key === 'Home' || event.key === 'End')) {
      event.preventDefault(); event.currentTarget.scrollTop = event.key === 'End' ? event.currentTarget.scrollHeight : 0
    }
  }}>
    {large ? <div style={{ height: virtual.getTotalSize(), position: 'relative' }}>{items.map(item => row(item.track, item.offset))}</div> : items.map(item => row(item.track))}
  </div>
}
