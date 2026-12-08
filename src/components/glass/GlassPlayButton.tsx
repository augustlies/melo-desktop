import type { ReactNode } from 'react'

type GlassPlayButtonProps = {
  label: string
  onClick: () => void
  children: ReactNode
  solid?: boolean
  disabled?: boolean
  loading?: boolean
}

/** The primary transport action: the one ink-filled object in the bar. */
export function GlassPlayButton({ label, onClick, children, solid = false, disabled = false, loading = false }: GlassPlayButtonProps) {
  return <button className={`play-button ${solid ? 'solid-play-button' : 'glass-play-button'}`} disabled={disabled || loading} aria-busy={loading} aria-label={label} onClick={onClick}>
    {loading ? <span className="play-spinner" aria-hidden="true" /> : children}
  </button>
}
