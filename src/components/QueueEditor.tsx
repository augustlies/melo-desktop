import { useLayoutEffect, useRef, useState } from 'react'
import { useVirtualizer } from '@tanstack/react-virtual'
import { ArrowDown, ArrowUp, AudioLines, Play, X } from 'lucide-react'
import { useLanguage } from '../lib/useLanguage'
import type { PlayableTrack } from '../lib/usePlayer'
import './QueueEditor.css'

export function QueueEditor({ tracks, currentKey, onChange, onSelect }: {
  tracks: PlayableTrack[]; currentKey: string
  onChange: (tracks: PlayableTrack[]) => void; onSelect: (track: PlayableTrack) => void
}) {
  const { t } = useLanguage()
  const scroll = useRef<HTMLDivElement>(null)
  const pendingFocus = useRef<{ key: string; action: string } | null>(null)
  const [notice, setNotice] = useState('')
  const large = tracks.length > 50
  const virtual = useVirtualizer({ count: tracks.length, getItemKey: index => tracks[index].key,
    getScrollElement: () => scroll.current, estimateSize: () => 72, overscan: 4, enabled: large })
  useLayoutEffect(() => {
    const target = pendingFocus.current
    if (!target) return
    const row = Array.from(scroll.current?.querySelectorAll<HTMLElement>('[data-queue-key]') || [])
      .find(element => element.dataset.queueKey === target.key)
    const button = row?.querySelector<HTMLButtonElement>(`[data-action="${target.action}"]:not(:disabled)`)
      || row?.querySelector<HTMLButtonElement>('[data-action="play"]')
    if (button) { button.focus({ preventScroll: large }); pendingFocus.current = null }
  })

  function move(index: number, direction: number, action: string) {
    const target = index + direction
    if (target < 0 || target >= tracks.length) return
    const next = [...tracks]
    ;[next[index], next[target]] = [next[target], next[index]]
    pendingFocus.current = { key: tracks[index].key, action }
    if (large) virtual.scrollToIndex(target, { align: 'auto' })
    onChange(next)
    setNotice(t(`已移动至第 ${target + 1} 首`, `Moved to position ${target + 1}`))
  }
  function remove(index: number) {
    if (tracks[index].key === currentKey) return
    const next = tracks.filter((_, i) => i !== index)
    const target = Math.min(index, next.length - 1)
    if (target >= 0) pendingFocus.current = { key: next[target].key, action: 'remove' }
    if (large) virtual.scrollToIndex(Math.max(0, target), { align: 'auto' })
    onChange(next)
    setNotice(t('已从队列移除', 'Removed from queue'))
  }
  const items = large ? virtual.getVirtualItems().map(item => ({ index: item.index, offset: item.start }))
    : tracks.map((_, index) => ({ index, offset: undefined }))
  return <section className="queue-editor" aria-label={t('编辑播放队列', 'Edit play queue')}>
    <div className="queue-toolbar"><span>{t(`${tracks.length} 首歌曲`, `${tracks.length} tracks`)}</span>
      <button type="button" disabled={!tracks.some(track => track.key !== currentKey)} onClick={() => {
        const remaining = tracks.filter(track => track.key === currentKey)
        if (remaining[0]) pendingFocus.current = { key: remaining[0].key, action: 'play' }
        else scroll.current?.focus()
        if (scroll.current) scroll.current.scrollTop = 0
        onChange(remaining)
        setNotice(t('已清空其余曲目', 'Other tracks cleared'))
      }}>{t('清空其余曲目', 'Clear other tracks')}</button></div>
    <p className="queue-hint">{t('仅修改播放队列，不影响曲库。可用上移/下移按钮或 Alt + ↑ / ↓ 排序。', 'Only the queue changes. Reorder with the arrow buttons or Alt + ↑ / ↓.')}</p>
    <div className="queue-scroll" ref={scroll} tabIndex={0} aria-label={t('队列曲目', 'Queued tracks')} onKeyDown={event => {
      if (event.target === event.currentTarget && (event.key === 'Home' || event.key === 'End')) {
        event.preventDefault(); event.currentTarget.scrollTop = event.key === 'End' ? event.currentTarget.scrollHeight : 0
      }
    }}>
      <div className="queue-list" style={large ? { height: virtual.getTotalSize(), position: 'relative' } : undefined}>
        {items.map(({ index, offset }) => {
          const track = tracks[index], current = track.key === currentKey
          return <div className={`queue-row ${current ? 'queue-current' : ''}`} key={track.key} data-queue-key={track.key}
            role="group" aria-label={`${index + 1}. ${track.title} — ${track.artist}`}
            style={offset === undefined ? undefined : { position: 'absolute', top: 0, left: 0, width: '100%', transform: `translateY(${offset}px)` }}
            onKeyDown={event => {
              if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || event.nativeEvent.isComposing || event.defaultPrevented || event.repeat) return
              if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return
              event.preventDefault()
              move(index, event.key === 'ArrowUp' ? -1 : 1, (event.target as HTMLElement).dataset.action || 'play')
            }}>
            <button type="button" className="queue-track" data-action="play" aria-current={current ? 'true' : undefined}
              aria-label={t(`播放 ${track.title}`, `Play ${track.title}`)} onClick={() => onSelect(track)}>
              <span className={`cover ${track.art}`} aria-hidden="true" /><span><strong>{track.title}</strong><small>{current ? t('当前曲目', 'Current track') + ' · ' : ''}{track.artist}</small></span>
              {current ? <AudioLines size={16} aria-hidden="true" /> : <Play size={16} aria-hidden="true" />}
            </button>
            <div className="queue-actions">
              <button type="button" data-action="up" disabled={index === 0} aria-label={t(`上移 ${track.title}`, `Move up ${track.title}`)} onClick={() => move(index, -1, 'up')}><ArrowUp size={15} /></button>
              <button type="button" data-action="down" disabled={index === tracks.length - 1} aria-label={t(`下移 ${track.title}`, `Move down ${track.title}`)} onClick={() => move(index, 1, 'down')}><ArrowDown size={15} /></button>
              <button type="button" data-action="remove" disabled={current} title={current ? t('保留当前曲目，继续播放', 'Keep the current track playing') : undefined}
                aria-label={t(`移除 ${track.title}`, `Remove ${track.title}`)} onClick={() => remove(index)}><X size={15} /></button>
            </div>
          </div>
        })}
      </div>
      {!tracks.length && <p className="queue-empty">{t('队列是空的。从曲库或搜索选一首开始吧。', 'Your queue is empty. Choose a track from Library or Search.')}</p>}
    </div>
    <span className="queue-notice" role="status" aria-live="polite">{notice}</span>
  </section>
}
