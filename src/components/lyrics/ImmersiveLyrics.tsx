import { useEffect, useRef, type RefObject } from 'react'
import type { Lyrics } from '../../lib/ipc'
import type { PlaybackClock } from '../../lib/usePlayer'
import { useLanguage } from '../../lib/useLanguage'
import './lyrics.css'

/** Last start <= position. Empty timelines and instrumental gaps have no active line. */
function activeIndex(starts: number[], position: number) {
  let low = 0, high = starts.length
  while (low < high) { const mid = (low + high) >>> 1; if (starts[mid] <= position) low = mid + 1; else high = mid }
  return low - 1
}

/** Every animation frame reads the existing low-frequency anchor; no React state or events. */
export function ImmersiveLyrics({ lyrics, clock, onSeek, reducedMotion = false }: {
  lyrics: Lyrics; clock: RefObject<PlaybackClock>; onSeek: (position: number) => void; reducedMotion?: boolean
}) {
  const { t } = useLanguage()
  const viewport = useRef<HTMLDivElement>(null)
  const content = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const view = viewport.current, root = content.current
    if (!view || !root) return
    const rows = Array.from(root.querySelectorAll<HTMLElement>('.lyric-line'))
    const words = rows.map(row => Array.from(row.querySelectorAll<HTMLElement>('.lyric-word')))
    const timed = lyrics.lines.map((line, index) => ({ line, index })).filter(({ line }) => line.startMs !== null)
    const starts = timed.map(({ line }) => line.startMs!)
    let frame = 0, active = -1, previousPosition = -1, previousHeight = -1
    let offset = 0, velocity = 0, target = 0, lastFrame = performance.now(), appliedTransform = ''
    function progress(index: number, position: number) {
      lyrics.lines[index].words.forEach((word, j) => {
        const value = Math.max(0, Math.min(1, word.endMs > word.startMs ? (position - word.startMs) / (word.endMs - word.startMs) : Number(position >= word.startMs)))
        const css = `${(value * 100).toFixed(2)}%`
        if (words[index][j]?.style.getPropertyValue('--word-progress') !== css) words[index][j]?.style.setProperty('--word-progress', css)
      })
    }
    function tick(now: number) {
      const anchor = clock.current
      const position = Math.max(0, Math.min(anchor.durationMs || Infinity, anchor.positionMs + (anchor.playing ? now - anchor.at : 0)))
      const dt = Math.min(0.032, Math.max(0.001, (now - lastFrame) / 1000)); lastFrame = now
      if (position !== previousPosition || view!.clientHeight !== previousHeight) {
        const item = timed[activeIndex(starts, position)]
        const next = item && position < (item.line.endMs ?? Infinity) ? item.index : -1
        if (next !== active) {
          if (active >= 0) { rows[active].dataset.active = 'false'; rows[active].removeAttribute('aria-current'); progress(active, position) }
          active = next
          if (active >= 0) { rows[active].dataset.active = 'true'; rows[active].setAttribute('aria-current', 'true') }
        }
        // Reset all word states on seeks, including backwards jumps across multiple lines.
        if (previousPosition < 0 || position < previousPosition || position - previousPosition > 300) {
          rows.forEach((_, i) => progress(i, position))
          velocity = 0
        } else if (active >= 0) progress(active, position)
        if (active >= 0) target = Math.max(0, rows[active].offsetTop - view!.clientHeight * 0.38 + rows[active].offsetHeight / 2)
        else if (position < (starts[0] ?? Infinity)) target = 0
        previousHeight = view!.clientHeight
        if (reducedMotion || !anchor.playing || Math.abs(position - previousPosition) > 300) { offset = target; velocity = 0 }
        previousPosition = position
      }
      if (Math.abs(target - offset) > 0.1 || Math.abs(velocity) > 0.1) {
        if (reducedMotion) { offset = target; velocity = 0 }
        else { velocity += ((target - offset) * 140 - velocity * 24) * dt; offset += velocity * dt }
      }
      const transform = `translate3d(0,${(-offset).toFixed(2)}px,0)`
      if (appliedTransform !== transform) { root!.style.transform = transform; appliedTransform = transform }
      frame = requestAnimationFrame(tick)
    }
    frame = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(frame)
  }, [lyrics, clock, reducedMotion])
  const synced = lyrics.lines.some(line => line.startMs !== null)
  return <div className={`lyrics-viewport ${synced ? 'synced' : 'plain'}`} ref={viewport} role="region" aria-label={t('歌词')} tabIndex={0}>
    <div className="lyrics-lines" ref={content}>
      {lyrics.lines.map((line, i) => <div key={i} className="lyric-line" data-active="false">
        <button disabled={line.startMs === null} onClick={() => line.startMs !== null && onSeek(line.startMs)} aria-label={line.startMs === null ? undefined : `${t('跳转到歌词')} ${line.text}`}>
          {line.words.length ? line.words.map((word, j) => <span className="lyric-word" key={j}>{word.text}</span>) : <span>{line.text}</span>}
        </button>
        {line.translation && <p className="lyric-translation">{line.translation}</p>}
      </div>)}
    </div>
  </div>
}
