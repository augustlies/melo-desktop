import { act, renderHook } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { miniPlayerWindow } from './ipc'
import { useMiniPlayer } from './useMiniPlayer'

vi.mock('./ipc', () => ({ miniPlayerWindow: vi.fn() }))

describe('mini player operation fences', () => {
  it('admits only one window operation and applies the acknowledged mode', async () => {
    let finish!: (value: Awaited<ReturnType<typeof miniPlayerWindow>>) => void
    vi.mocked(miniPlayerWindow).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    const { result } = renderHook(useMiniPlayer)
    let entering!: Promise<boolean>
    act(() => { entering = result.current.change('enter') })
    expect(result.current.busy).toBe(true)
    await act(async () => { expect(await result.current.change('exit')).toBe(false) })
    expect(miniPlayerWindow).toHaveBeenCalledTimes(1)
    await act(async () => { finish({ mini: true, pinned: false, error: null }); await entering })
    expect(result.current.mini).toBe(true)
    expect(document.documentElement).toHaveAttribute('data-mini-player')
  })

  it('shows a partial-restore failure with an available return action and supports retry', async () => {
    vi.mocked(miniPlayerWindow).mockResolvedValueOnce({ mini: true, pinned: false, error: 'resize failed' })
    const { result } = renderHook(useMiniPlayer)
    await act(async () => { expect(await result.current.change('enter')).toBe(false) })
    expect(result.current.mini).toBe(true)
    expect(result.current.error).toBe('resize failed')
    vi.mocked(miniPlayerWindow).mockResolvedValueOnce({ mini: false, pinned: false, error: null })
    await act(async () => { expect(await result.current.change('exit')).toBe(true) })
    expect(result.current.mini).toBe(false)
    expect(result.current.error).toBeNull()
  })

  it('discards acknowledgements after unmount and removes compact document styling', async () => {
    let finish!: (value: Awaited<ReturnType<typeof miniPlayerWindow>>) => void
    vi.mocked(miniPlayerWindow).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    const { result, unmount } = renderHook(useMiniPlayer)
    let entering!: Promise<boolean>
    act(() => { entering = result.current.change('enter') })
    unmount()
    await act(async () => { finish({ mini: true, pinned: false, error: null }); expect(await entering).toBe(false) })
    expect(document.documentElement).not.toHaveAttribute('data-mini-player')
  })
})
