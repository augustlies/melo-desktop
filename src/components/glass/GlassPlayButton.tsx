import type { ReactNode } from 'react'
import { useLens } from './useLens'
import { LENS } from './GlassSurface'

type GlassPlayButtonProps = {
  label: string
  onClick: () => void
  children: ReactNode
  solid?: boolean
  disabled?: boolean
  loading?: boolean
}

/** The primary transport action: a bright, solid-filled lens so it reads first. */
export function GlassPlayButton({ label, onClick, children, solid = false, disabled = false, loading = false }: GlassPlayButtonProps) {
  const ref = useLens<HTMLButtonElement>(LENS.control, !solid)
  if (solid) return <button className="play-button solid-play-button" disabled={disabled || loading} aria-busy={loading} aria-label={label} onClick={onClick}>{children}</button>
  return <button ref={ref} className="play-button glass glass-play-button" data-finish="regular" disabled={disabled || loading} aria-busy={loading} aria-label={label} onClick={onClick}>
    {loading ? <span className="play-spinner" aria-hidden="true" /> : children}
  </button>
}
