import { describe, expect, it, vi } from 'vitest'
import { createWindowPresentation, type WindowPort } from './windowPresentation'

function fixture() {
  const state = { size: { width: 1920, height: 1230 }, position: { x: 180, y: 135 }, maximized: false, fullscreen: false, pinned: false, resizable: true }
  const port: WindowPort = {
    innerSize: vi.fn(async () => ({ ...state.size })), outerPosition: vi.fn(async () => ({ ...state.position })),
    isMaximized: vi.fn(async () => state.maximized), isFullscreen: vi.fn(async () => state.fullscreen),
    isAlwaysOnTop: vi.fn(async () => state.pinned), isResizable: vi.fn(async () => state.resizable),
    unmaximize: vi.fn(async () => { state.maximized = false }), maximize: vi.fn(async () => { state.maximized = true }),
    setFullscreen: vi.fn(async value => { state.fullscreen = value }), setAlwaysOnTop: vi.fn(async value => { state.pinned = value }),
    setResizable: vi.fn(async value => { state.resizable = value }), setPosition: vi.fn(async value => { state.position = value }),
    setPhysicalSize: vi.fn(async value => { state.size = value }), setLogicalSize: vi.fn(async (width, height) => { state.size = { width: width * 1.5, height: height * 1.5 } }),
    setLogicalMinSize: vi.fn(async () => {}),
  }
  return { state, port, controller: createWindowPresentation(port) }
}

describe('compact native window presentation', () => {
  it('restores physical geometry and original topmost state after pinning and dragging the mini window', async () => {
    const { state, port, controller } = fixture()
    const original = structuredClone(state)
    await controller.mode(true)
    expect(state.size).toEqual({ width: 630, height: 390 }) // mixed DPI: deliberate logical preset
    expect(state.resizable).toBe(true)
    await controller.pin(true)
    state.position = { x: 800, y: 650 }
    await controller.mode(false)
    expect(state).toEqual(original)
    expect(port.setLogicalMinSize).toHaveBeenLastCalledWith(900, 600)
    expect(controller.state()).toEqual({ mini: false, pinned: false })
  })

  it('saves the normal bounds from a maximized/fullscreen window and reapplies its original mode', async () => {
    const { state, port, controller } = fixture()
    state.maximized = state.fullscreen = state.pinned = true
    vi.mocked(port.unmaximize).mockImplementation(async () => { state.maximized = false; state.size = { width: 1350, height: 900 } })
    await controller.mode(true)
    expect(controller.state()).toEqual({ mini: true, pinned: true })
    await controller.pin(false)
    await controller.mode(false)
    expect(state).toMatchObject({ size: { width: 1350, height: 900 }, maximized: true, fullscreen: true, pinned: true })
  })

  it('serializes overlapping enter/pin/exit and never overwrites the original bounds on duplicate enter', async () => {
    const { state, port, controller } = fixture()
    const original = structuredClone(state)
    await Promise.all([controller.mode(true), controller.mode(true), controller.pin(true), controller.mode(false)])
    expect(state).toEqual(original)
    expect(port.setLogicalSize).toHaveBeenCalledTimes(1)
  })

  it('rolls back a partial entry failure and keeps the next operation usable', async () => {
    const { state, port, controller } = fixture()
    const original = structuredClone(state)
    vi.mocked(port.setResizable).mockRejectedValueOnce(new Error('window unavailable'))
    await expect(controller.mode(true)).rejects.toThrow('window unavailable')
    expect(state).toEqual(original)
    expect(controller.state().mini).toBe(false)
    await controller.mode(true)
    expect(controller.state().mini).toBe(true)
  })

  it('keeps resizing enabled when the OS acknowledges a requested size before actual allocation', async () => {
    const { state, port, controller } = fixture()
    let requested: { width: number; height: number } | null = null
    vi.mocked(port.setLogicalSize).mockImplementation(async (width, height) => { requested = { width: width * 1.5, height: height * 1.5 } })
    await controller.mode(true)
    expect(port.setResizable).not.toHaveBeenCalledWith(false)
    expect(state.resizable).toBe(true)
    // The actual allocation can arrive after the request acknowledgement.
    state.size = requested!
    expect(state.size).toEqual({ width: 630, height: 390 })
    expect(controller.state().mini).toBe(true)
  })

  it('retains the original snapshot when restore fails so the user can retry safely', async () => {
    const { state, port, controller } = fixture()
    const original = structuredClone(state)
    await controller.mode(true)
    vi.mocked(port.setPhysicalSize).mockRejectedValueOnce(new Error('temporary resize failure'))
    await expect(controller.mode(false)).rejects.toThrow('temporary resize failure')
    expect(controller.state().mini).toBe(true)
    await controller.mode(false)
    expect(state).toEqual(original)
  })

  it('waits for delayed normal geometry after unmaximize and before restoring maximized mode', async () => {
    const { state, port, controller } = fixture()
    const normalSize = { width: 1350, height: 900 }, normalPosition = { x: 140, y: 110 }
    state.maximized = true
    vi.mocked(port.unmaximize).mockImplementationOnce(async () => {
      state.maximized = false
      setTimeout(() => { state.size = normalSize; state.position = normalPosition }, 80)
    })
    await controller.mode(true)
    vi.mocked(port.maximize).mockImplementation(async () => {
      expect(state.size).toEqual(normalSize)
      expect(state.position).toEqual(normalPosition)
      state.maximized = true
    })
    await controller.mode(false)
    expect(state).toMatchObject({ size: normalSize, position: normalPosition, maximized: true })
  })
})
