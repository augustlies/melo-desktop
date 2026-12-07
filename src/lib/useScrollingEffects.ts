import { useEffect } from 'react'

/** Keep expensive live optics off the scrolling path, without React updates. */
export function useScrollingEffects(shell: HTMLElement | null) {
  useEffect(() => {
    if (!shell) return
    let frame = 0, lastScroll = 0, idleFrames = 0
    const checkIdle = (now: number) => {
      idleFrames++
      if (idleFrames >= 3 && now - lastScroll >= 180) {
        shell.removeAttribute('data-scrolling'); frame = 0
      } else frame = requestAnimationFrame(checkIdle)
    }
    const onScroll = () => {
      if (!shell.hasAttribute('data-scrolling')) shell.setAttribute('data-scrolling', '')
      lastScroll = performance.now(); idleFrames = 0
      if (!frame) frame = requestAnimationFrame(checkIdle)
    }
    shell.addEventListener('scroll', onScroll, { capture: true, passive: true })
    return () => {
      shell.removeEventListener('scroll', onScroll, true)
      cancelAnimationFrame(frame); shell.removeAttribute('data-scrolling')
    }
  }, [shell])
}
