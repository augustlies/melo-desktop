/** Window operations are serialized separately from playback. All geometry is
 * physical except the two deliberate logical size presets supplied by ipc.ts. */
export interface WindowPort {
  innerSize(): Promise<{ width: number; height: number }>
  outerPosition(): Promise<{ x: number; y: number }>
  isMaximized(): Promise<boolean>
  isFullscreen(): Promise<boolean>
  isAlwaysOnTop(): Promise<boolean>
  isResizable(): Promise<boolean>
  unmaximize(): Promise<void>
  maximize(): Promise<void>
  setFullscreen(value: boolean): Promise<void>
  setAlwaysOnTop(value: boolean): Promise<void>
  setResizable(value: boolean): Promise<void>
  setPosition(value: { x: number; y: number }): Promise<void>
  setPhysicalSize(value: { width: number; height: number }): Promise<void>
  setLogicalSize(width: number, height: number): Promise<void>
  setLogicalMinSize(width: number, height: number): Promise<void>
}

type Snapshot = { size: { width: number; height: number }; position: { x: number; y: number }; maximized: boolean; fullscreen: boolean; pinned: boolean; resizable: boolean }

export function createWindowPresentation(port: WindowPort) {
  let saved: Snapshot | null = null
  let pinned = false
  let pending: Promise<unknown> = Promise.resolve()
  function serialize<T>(operation: () => Promise<T>): Promise<T> {
    const result = pending.then(operation)
    pending = result.catch(() => {})
    return result
  }
  async function settledBounds() {
    // Window-manager state flags and geometry do not update atomically. Wait
    // for normal bounds before saving or re-maximizing, including a quiet
    // interval after the last configure request rather than a single IPC read.
    let previous = '', stable = 0
    for (let attempt = 0; attempt < 50; attempt++) {
      const [size, position] = await Promise.all([port.innerSize(), port.outerPosition()])
      const signature = JSON.stringify([size.width, size.height, position.x, position.y])
      stable = signature === previous ? stable + 1 : 0
      if (stable >= 5) return { size, position }
      previous = signature
      await new Promise(resolve => setTimeout(resolve, 40))
    }
    throw new Error('Window geometry did not settle')
  }
  async function normalize() {
    await port.setFullscreen(false)
    await port.unmaximize()
    // Window-manager requests can be acknowledged before their state changes.
    for (let attempt = 0; attempt < 50; attempt++) {
      if (!await port.isFullscreen() && !await port.isMaximized()) return
      await new Promise(resolve => setTimeout(resolve, 20))
    }
    throw new Error('Window did not leave maximized/fullscreen mode')
  }
  async function restore(snapshot: Snapshot) {
    await normalize()
    await port.setResizable(true)
    await port.setLogicalMinSize(900, 600)
    await port.setPhysicalSize(snapshot.size)
    await port.setPosition(snapshot.position)
    await port.setAlwaysOnTop(snapshot.pinned)
    if (snapshot.maximized || snapshot.fullscreen || !snapshot.resizable) await settledBounds()
    await port.setResizable(snapshot.resizable)
    if (snapshot.maximized) await port.maximize()
    if (snapshot.fullscreen) await port.setFullscreen(true)
  }
  return {
    state: () => ({ mini: saved !== null, pinned }),
    mode(enabled: boolean) {
      return serialize(async () => {
        if (enabled === (saved !== null)) return
        if (!enabled) {
          await restore(saved!)
          saved = null
          pinned = false
          return
        }
        const [maximized, fullscreen, originalPinned, resizable, size, position] = await Promise.all([
          port.isMaximized(), port.isFullscreen(), port.isAlwaysOnTop(), port.isResizable(), port.innerSize(), port.outerPosition(),
        ])
        const snapshot = { maximized, fullscreen, pinned: originalPinned, resizable, size, position }
        try {
          await normalize()
          // The OS retains the normal bounds when unmaximizing. Save those,
          // rather than overwriting them with the maximized monitor dimensions.
          if (maximized || fullscreen) {
            const normal = await settledBounds()
            snapshot.size = normal.size
            snapshot.position = normal.position
          }
          await port.setLogicalMinSize(420, 260)
          await port.setResizable(true)
          await port.setLogicalSize(420, 260)
          // Leave compact resizing enabled: GTK's inner_size() can report the
          // requested size before actual allocation. Freezing here locks the old
          // large window. The 420x260 minimum keeps compact controls usable.
          saved = snapshot
          pinned = snapshot.pinned
        } catch (cause) {
          // Keep the snapshot if rollback fails, so the return action can retry.
          saved = snapshot
          try { await restore(snapshot); saved = null } catch { /* Retry through mode(false). */ }
          throw cause
        }
      })
    },
    pin(value: boolean) {
      return serialize(async () => {
        if (!saved) throw new Error('Mini player is not open')
        await port.setAlwaysOnTop(value)
        pinned = value
      })
    },
  }
}
