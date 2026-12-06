import { useRef, type CSSProperties } from 'react'
import { useVirtualizer } from '@tanstack/react-virtual'
import { AudioLines, Heart, Ban } from 'lucide-react'
import type { PlayableTrack } from '../lib/usePlayer'
import { formatTime } from './PlaybackTimeline'

export function TrackList({ tracks, currentKey, liked, onSelect, onLike, onBan }: {
  tracks: PlayableTrack[]; currentKey: string; liked: boolean; onSelect: (track: PlayableTrack) => void; onLike: (track: PlayableTrack) => void; onBan?: (track: PlayableTrack) => void
}) {
  const scroll = useRef<HTMLDivElement>(null)
  const large = tracks.length > 50
  const virtual = useVirtualizer({ count: tracks.length, getScrollElement: () => scroll.current, estimateSize: () => 63, overscan: 6, enabled: large })
  const items = large ? virtual.getVirtualItems().map(item => ({ track: tracks[item.index], offset: item.start })) : tracks.map(track => ({ track, offset: undefined }))
  function row(track: PlayableTrack, offset?: number) {
    return <div className={`track-row ${track.key === currentKey ? 'current' : ''}`} style={offset === undefined ? undefined : { position: 'absolute', top: 0, left: 0, width: '100%', transform: `translateY(${offset}px)` } as CSSProperties} key={track.key} role="group" aria-label={`${track.title} - ${track.artist}`} tabIndex={0} onClick={() => onSelect(track)} onKeyDown={event => { if ((event.key === 'Enter' || event.key === ' ') && event.target === event.currentTarget) { event.preventDefault(); onSelect(track) } }}>
      <span className={`cover track-cover ${track.art}`}>{track.key === currentKey && <AudioLines size={15} />}</span><span className="track-title"><strong>{track.title}</strong><small>{track.artist}</small></span><span className="track-album">{track.album}</span><button className={`like-button ${(track.loved ?? (track.key === currentKey && liked)) ? 'liked' : ''}`} aria-label="喜欢" onClick={event => { event.stopPropagation(); onLike(track) }}><Heart size={16} fill={(track.loved ?? (track.key === currentKey && liked)) ? 'currentColor' : 'none'} /></button>{onBan && <button className="like-button ban-button" aria-label={`不再推荐 ${track.title}`} title="永久屏蔽这首歌" onClick={event => { event.stopPropagation(); onBan(track) }}><Ban size={14} /></button>}<span className="track-time">{track.durationMs ? formatTime(track.durationMs) : '—'}</span>
    </div>
  }
  return <div ref={scroll} className={`track-list ${large ? 'virtual-track-list' : ''}`}>
    {large ? <div style={{ height: virtual.getTotalSize(), position: 'relative' }}>{items.map(item => row(item.track, item.offset))}</div> : items.map(item => row(item.track))}
  </div>
}
