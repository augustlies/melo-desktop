import { Button } from 'glisse'
import type { ReactNode } from 'react'

type GlassPlayButtonProps = {
  label: string
  onClick: () => void
  children: ReactNode
  solid?: boolean
  disabled?: boolean
  loading?: boolean
}

/** Small-area glass control; keep glisse away from scrolling/library content. */
export function GlassPlayButton({ label, onClick, children, solid = false, disabled = false, loading = false }: GlassPlayButtonProps) {
  if (solid) return <button className="play-button solid-play-button" disabled={disabled || loading} aria-busy={loading} aria-label={label} onClick={onClick}>{children}</button>
  return (
    <Button
      aria-label={label}
      disabled={disabled}
      loading={loading}
      className="play-button glass-play-button"
      onClick={onClick}
      size="sm"
      variant="glass"
      icon={children}
    />
  )
}
