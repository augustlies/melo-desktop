import { useLanguage } from '../lib/useLanguage'
import { useEffect, useRef, type RefObject } from 'react'
import type { PlaybackClock } from '../lib/usePlayer'
export const formatTime = (ms: number) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}`

/** Position changes DOM directly; animation frames never render the React tree. */
export function PlaybackTimeline({ clock, onSeek, disabled }: { clock: RefObject<PlaybackClock>; onSeek: (ms: number) => void; disabled: boolean }) {
  const { t } = useLanguage()
  const range = useRef<HTMLInputElement>(null)
  const elapsed = useRef<HTMLSpanElement>(null)
  const duration = useRef<HTMLSpanElement>(null)
  const dragging = useRef(false)
  useEffect(() => {
    let frame = 0
    function tick() {
      const anchor = clock.current
      const position = Math.min(anchor.durationMs, anchor.positionMs + (anchor.playing ? performance.now() - anchor.at : 0))
      if (range.current && !dragging.current) {
        const max = String(anchor.durationMs || 1)
        const value = String(position)
        const progress = `${anchor.durationMs ? position / anchor.durationMs * 100 : 0}%`
        if (range.current.max !== max) range.current.max = max
        if (range.current.value !== value) range.current.value = value
        if (range.current.style.getPropertyValue('--progress') !== progress) range.current.style.setProperty('--progress', progress)
      }
      const elapsedText = formatTime(position), durationText = formatTime(anchor.durationMs)
      if (elapsed.current && !dragging.current && elapsed.current.textContent !== elapsedText) elapsed.current.textContent = elapsedText
      if (duration.current && duration.current.textContent !== durationText) duration.current.textContent = durationText
      frame = requestAnimationFrame(tick)
    }
    frame = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(frame)
  }, [clock])
  return <div className="timeline"><span ref={elapsed}>0:00</span><input aria-label={t("播放进度")} ref={range} type="range" min="0" defaultValue="0" step="1" disabled={disabled} onPointerDown={() => { dragging.current = true }} onPointerUp={event => { dragging.current = false; onSeek(Number(event.currentTarget.value)) }} onPointerCancel={() => { dragging.current = false }} onChange={event => {
    const position = Number(event.target.value)
    if (elapsed.current) elapsed.current.textContent = formatTime(position)
    event.target.style.setProperty('--progress', `${position / Number(event.target.max) * 100}%`)
    if (!dragging.current) onSeek(position)
  }} /><span ref={duration}>0:00</span></div>
}
