import { Button } from 'glisse'
import type { ReactNode } from 'react'

type GlassPlayButtonProps = {
  label: string
  onClick: () => void
  children: ReactNode
}

/** Small-area glass control; keep glisse away from scrolling/library content. */
export function GlassPlayButton({ label, onClick, children }: GlassPlayButtonProps) {
  return (
    <Button
      aria-label={label}
      className="play-button glass-play-button"
      onClick={onClick}
      size="md"
      variant="glass"
    >
      {children}
    </Button>
  )
}
