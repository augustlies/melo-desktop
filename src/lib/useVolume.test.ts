import { act, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as ipc from './ipc'
import { useVolume } from './useVolume'

vi.mock('./ipc', () => ({ isDesktop: () => true, setVolume: vi.fn() }))
const ack: ipc.PlayerAck = { requestId: 1, accepted: true, error: null }
beforeEach(() => { vi.resetAllMocks(); vi.mocked(ipc.setVolume).mockResolvedValue(ack) })

describe('native volume preference delivery', () => {
  it('accumulates held-key adjustments without losing batched steps and clamps both ends', async () => {
    const { result } = renderHook(useVolume)
    act(() => { result.current.change(42); result.current.toggle() })
    act(() => { result.current.adjust(-5); result.current.adjust(-5); result.current.adjust(-5) })
    expect(result.current.level).toBe(27); expect(result.current.silent).toBe(false)
    act(() => result.current.adjust(-1000)); expect(result.current.level).toBe(0)
    act(() => result.current.toggle()); expect(result.current.level).toBe(27)
    act(() => result.current.adjust(1000)); expect(result.current.level).toBe(100)
    act(() => result.current.adjust(NaN)); expect(result.current.level).toBe(100)
    await waitFor(() => expect(ipc.setVolume).toHaveBeenLastCalledWith(100, false))
  })
  it('restores mute before playback and remembers the last audible level through zero and remount', async () => {
    localStorage.setItem('melo-volume', JSON.stringify({ level: 42, muted: true, lastAudible: 42 }))
    const view = renderHook(useVolume)
    await waitFor(() => expect(ipc.setVolume).toHaveBeenCalledExactlyOnceWith(42, true))
    expect(view.result.current.silent).toBe(true)
    act(() => view.result.current.toggle())
    await waitFor(() => expect(ipc.setVolume).toHaveBeenLastCalledWith(42, false))
    act(() => view.result.current.change(0))
    await waitFor(() => expect(ipc.setVolume).toHaveBeenLastCalledWith(0, false))
    expect(view.result.current.silent).toBe(true)
    act(() => view.result.current.toggle())
    await waitFor(() => expect(ipc.setVolume).toHaveBeenLastCalledWith(42, false))
    act(() => view.result.current.toggle())
    await waitFor(() => expect(ipc.setVolume).toHaveBeenLastCalledWith(42, true))
    view.unmount()
    const remount = renderHook(useVolume)
    expect(remount.result.current.level).toBe(42)
    expect(remount.result.current.silent).toBe(true)
  })

  it('serializes slow IPC, coalesces rapid edits and ignores superseded failures', async () => {
    let resolve!: (value: typeof ack) => void
    vi.mocked(ipc.setVolume).mockImplementationOnce(() => new Promise(done => { resolve = done }))
    const { result } = renderHook(useVolume)
    await waitFor(() => expect(ipc.setVolume).toHaveBeenCalledOnce())
    act(() => result.current.change(70))
    act(() => result.current.change(30))
    act(() => result.current.toggle())
    expect(ipc.setVolume).toHaveBeenCalledOnce()
    await act(async () => resolve({ ...ack, accepted: false, error: 'old failure' }))
    await waitFor(() => expect(ipc.setVolume).toHaveBeenCalledTimes(2))
    expect(ipc.setVolume).toHaveBeenLastCalledWith(30, true)
    expect(result.current.error).toBeNull()
  })

  it('reports the current native failure and can retry the same volume', async () => {
    vi.mocked(ipc.setVolume).mockResolvedValueOnce({ ...ack, accepted: false, error: 'synthetic engine unavailable' })
    const { result } = renderHook(useVolume)
    await waitFor(() => expect(result.current.error).toContain('synthetic engine unavailable'))
    act(() => result.current.retry())
    await waitFor(() => expect(ipc.setVolume).toHaveBeenCalledTimes(2))
    expect(result.current.error).toBeNull()
  })

  it('rejects damaged preferences and bounds UI values without losing mute restoration', async () => {
    localStorage.setItem('melo-volume', '{bad')
    const { result } = renderHook(useVolume)
    expect(result.current.level).toBe(100)
    act(() => result.current.change(-1))
    expect(result.current.level).toBe(0)
    act(() => result.current.change(1000))
    expect(result.current.level).toBe(100)
    act(() => result.current.change(Number.NaN))
    expect(result.current.level).toBe(100)
    act(() => result.current.change(25.4))
    await waitFor(() => expect(ipc.setVolume).toHaveBeenLastCalledWith(25, false))
  })

  it('does not write native state after unmount while an earlier command is pending', async () => {
    let resolve!: (value: typeof ack) => void
    vi.mocked(ipc.setVolume).mockImplementationOnce(() => new Promise(done => { resolve = done }))
    const view = renderHook(useVolume)
    await waitFor(() => expect(ipc.setVolume).toHaveBeenCalledOnce())
    act(() => view.result.current.change(25))
    view.unmount()
    await act(async () => resolve(ack))
    expect(ipc.setVolume).toHaveBeenCalledOnce()
  })
})
