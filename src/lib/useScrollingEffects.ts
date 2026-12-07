import { useEffect } from 'react'

/** Keep expensive live optics off the scrolling path, without React updates. */
export function useScrollingEffects(shell: HTMLElement | null) {
  useEffect(() => {
    if (!shell) return
    let timer: ReturnType<typeof setTimeout> | undefined
    const onScroll = () => {
      if (!shell.hasAttribute('data-scrolling')) shell.setAttribute('data-scrolling', '')
      clearTimeout(timer)
      timer = setTimeout(() => shell.removeAttribute('data-scrolling'), 180)
    }
    shell.addEventListener('scroll', onScroll, { capture: true, passive: true })
    return () => {
      shell.removeEventListener('scroll', onScroll, true)
      clearTimeout(timer); shell.removeAttribute('data-scrolling')
    }
  }, [shell])
}
