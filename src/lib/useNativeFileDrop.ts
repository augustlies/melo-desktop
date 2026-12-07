import { useEffect, useRef, useState } from 'react'
import { onNativeFileDrop } from './ipc'

/** The listener exists only while Library is mounted; paths are never retained. */
export function useNativeFileDrop(onDrop: (paths: string[]) => void, onError: (error: string) => void, blocked: boolean) {
  const [dragging, setDragging] = useState(false)
  const handlers = useRef({ onDrop, onError, blocked })
  handlers.current = { onDrop, onError, blocked }
  useEffect(() => {
    let disposed = false
    let unlisten: (() => void) | null = null
    void onNativeFileDrop(event => {
      if (disposed) return
      if (event.type !== 'enter') setDragging(false)
      if (handlers.current.blocked || document.querySelector('dialog[open]')) return
      if (event.type === 'enter') setDragging(true)
      if (event.type === 'drop' && event.paths.length) handlers.current.onDrop(event.paths)
    }).then(stop => { if (disposed) stop?.(); else unlisten = stop })
      .catch(cause => { if (!disposed) handlers.current.onError(String(cause)) })
    return () => { disposed = true; unlisten?.() }
  }, [])
  return dragging && !blocked
}
