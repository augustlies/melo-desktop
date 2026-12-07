import { fireEvent, render } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import { useScrollingEffects } from './useScrollingEffects'

it('keeps frost through slow continuous scrolling and restores after idle frames without rendering', () => {
  let callback!: FrameRequestCallback
  let now = 0
  vi.spyOn(performance, 'now').mockImplementation(() => now)
  vi.stubGlobal('requestAnimationFrame', (next: FrameRequestCallback) => { callback = next; return 1 })
  vi.stubGlobal('cancelAnimationFrame', vi.fn())
  const shell = document.createElement('div'), content = document.createElement('div')
  shell.appendChild(content)
  const renders = vi.fn()
  function Host() { renders(); useScrollingEffects(shell); return null }
  const view = render(<Host />)
  try {
    for (let index = 0; index < 6; index++) {
      fireEvent.scroll(content)
      now += 260; callback(now)
      expect(shell).toHaveAttribute('data-scrolling')
    }
    now += 260; callback(now)
    expect(shell).toHaveAttribute('data-scrolling')
    now += 260; callback(now)
    expect(shell).not.toHaveAttribute('data-scrolling')
    expect(renders).toHaveBeenCalledTimes(1)
    fireEvent.scroll(content); view.unmount()
    expect(shell).not.toHaveAttribute('data-scrolling')
  } finally { view.unmount(); vi.restoreAllMocks(); vi.unstubAllGlobals() }
})
