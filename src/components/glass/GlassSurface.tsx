import { useLanguage } from '../../lib/useLanguage'
import { useEffect, useRef, type ButtonHTMLAttributes, type CSSProperties, type HTMLAttributes, type ReactNode } from 'react'
import { X } from 'lucide-react'
import { useLens } from './useLens'
import type { LensOptions } from './lens'
import './glass.css'

/**
 * Melo's material system. Two layers, following Liquid Glass:
 *  - Content layer (artwork, lists, text): opaque, never refracted.
 *  - Control layer (capsule, toolbar, sidebar, selection, sheets): glass that
 *    floats above content, bends its edges and brightens what is beneath.
 * Only control-layer surfaces own a backdrop filter; content buttons use a
 * tinted fill with the same rim language but no backdrop work.
 */
export const LENS = {
  capsule: { bezel: 28, strength: 72, dispersion: .12 },
  panel: { bezel: 22, strength: 40, dispersion: .08 },
  control: { bezel: 14, strength: 30, dispersion: .1 },
  pill: { bezel: 12, strength: 22, dispersion: .06 },
  sheet: { bezel: 28, strength: 46, dispersion: .06 },
} satisfies Record<string, LensOptions>

type Finish = 'clear' | 'regular'

export function GlassSurface({ solid = false, finish = 'clear', lens = 'panel', children, className = '', ...props }:
  HTMLAttributes<HTMLDivElement> & { solid?: boolean; finish?: Finish; lens?: keyof typeof LENS; children?: ReactNode }) {
  const ref = useLens<HTMLDivElement>(LENS[lens], !solid)
  if (solid) return <div {...props} className={`solid-surface ${className}`}>{children}</div>
  return <div {...props} ref={ref} data-finish={finish} className={`glass ${className}`}>{children}</div>
}

/**
 * A button. `floating` puts it on the control layer (toolbar, overlays) as real
 * glass; otherwise it is a tinted content-layer button.
 */
export function GlassAction({ solid = false, floating = false, icon, children, className = '', ...props }:
  ButtonHTMLAttributes<HTMLButtonElement> & { solid?: boolean; floating?: boolean; icon?: ReactNode }) {
  const lensRef = useLens<HTMLButtonElement>(LENS.control, floating && !solid)
  const iconOnly = !children
  const shape = iconOnly ? ' icon-only' : ''
  if (solid) return <button {...props} className={`solid-action${shape} ${className}`}>{icon}{children}</button>
  if (floating) return <button {...props} ref={lensRef} className={`glass glass-button${shape} ${className}`}>{icon}{children}</button>
  return <button {...props} className={`tinted-action${shape} ${className}`}>{icon}{children}</button>
}

export function GlassSlider({ solid, label, value, onValueChange }: { solid: boolean; label: string; value: number; onValueChange: (value: number) => void }) {
  return <input className={solid ? 'solid-slider' : 'melo-range'} aria-label={label} type="range" min={0} max={100} step={1} value={value}
    style={{ '--progress': `${value}%` } as CSSProperties} onChange={event => onValueChange(Number(event.target.value))} />
}

export function GlassNavItem({ solid, selected, children, className = '', ...props }:
  ButtonHTMLAttributes<HTMLButtonElement> & { solid: boolean; selected: boolean }) {
  return <button {...props} aria-current={selected ? 'page' : undefined} className={`nav-item ${selected ? 'selected' : ''} ${className}`}>
    {selected && <GlassSurface aria-hidden="true" solid={solid} lens="pill" className="nav-lens" />}
    <span className="nav-content">{children}</span>
  </button>
}

/** Modal sheet on the native top layer: built-in focus trap, Escape and focus restore. */
export function GlassModal({ solid, open, onOpenChange, title, children }:
  { solid: boolean; open: boolean; onOpenChange: (open: boolean) => void; title: string; children: ReactNode }) {
  const { t } = useLanguage()
  const ref = useRef<HTMLDialogElement>(null)
  const lensRef = useLens<HTMLDivElement>(LENS.sheet, !solid && open)
  useEffect(() => {
    const dialog = ref.current
    if (!dialog) return
    if (open && !dialog.open) dialog.showModal?.()
    else if (!open && dialog.open) dialog.close()
    return () => { if (dialog.open) dialog.close() }
  }, [open])
  return <dialog ref={ref} aria-label={title} className={solid ? 'solid-modal' : 'glass-modal'}
    onCancel={event => { event.preventDefault(); onOpenChange(false) }}
    onClick={event => { if (event.target === event.currentTarget) onOpenChange(false) }}>
    {open && <div ref={lensRef} className={solid ? 'sheet-body' : 'sheet-body glass'} data-finish="regular">
      <div className="sheet-heading"><h2>{title}</h2><button className="sheet-close" aria-label={t('关闭')} onClick={() => onOpenChange(false)}><X size={17} /></button></div>
      <div className="sheet-content">{children}</div>
    </div>}
  </dialog>
}
