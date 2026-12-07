import { useLanguage } from '../../lib/useLanguage'
import { Button, Glass, Modal, Slider } from 'glisse'
import { useEffect, useRef } from 'react'
import { X } from 'lucide-react'
import type { ButtonHTMLAttributes, CSSProperties, HTMLAttributes, ReactNode } from 'react'
import './glass.css'

/** The scrolling library never owns an optical filter. Only these small,
 * stationary surfaces and transient controls instantiate Glisse's lenses. */
export function GlassSurface({ solid = false, finish = 'clear', children, className = '', ...props }:
  HTMLAttributes<HTMLDivElement> & { solid?: boolean; finish?: 'clear' | 'frost'; children: ReactNode }) {
  if (solid) return <div {...props} className={`solid-surface ${className}`}>{children}</div>
  return <Glass {...props} variant={finish === 'frost' ? 'regular' : 'clear'} className={`melo-glass ${className}`}>{children}</Glass>
}

export function GlassAction({ solid = false, icon, children, className = '', ...props }:
  ButtonHTMLAttributes<HTMLButtonElement> & { solid?: boolean; icon?: ReactNode }) {
  if (solid) return <button {...props} className={`solid-action ${className}`}>{icon}{children}</button>
  return <Button {...props} size="sm" icon={icon} className={`melo-glass-action ${className}`}>{children}</Button>
}

export function GlassSlider({ solid, label, value, onValueChange }: { solid: boolean; label: string; value: number; onValueChange: (value: number) => void }) {
  if (solid) return <input className="solid-slider" aria-label={label} type="range" min={0} max={100} step={1} value={value} onChange={event => onValueChange(Number(event.target.value))} />
  return <Slider aria-label={label} min={0} max={100} step={1} value={value} onValueChange={onValueChange} />
}

export function GlassNavItem({ solid, selected, children, ...props }:
  ButtonHTMLAttributes<HTMLButtonElement> & { solid: boolean; selected: boolean }) {
  return <button {...props} aria-current={selected ? 'page' : undefined} className={`nav-item ${selected ? 'selected' : ''}`}>
    {selected && <GlassSurface aria-hidden="true" solid={solid} className="nav-lens"><span /></GlassSurface>}
    <span className="nav-content">{children}</span>
  </button>
}

export function GlassModal({ solid, open, onOpenChange, title, children }:
  { solid: boolean; open: boolean; onOpenChange: (open: boolean) => void; title: string; children: ReactNode }) {
  if (solid) return <SolidModal open={open} onOpenChange={onOpenChange} title={title}>{children}</SolidModal>
  // Glisse owns the dialog's focus trap, top layer, Escape and focus restore.
  return <Modal open={open} onOpenChange={onOpenChange} title={title} className="melo-modal" style={{ '--lg-blur': '10px' } as CSSProperties}>
    {children}
  </Modal>
}

function SolidModal({ open, onOpenChange, title, children }: { open: boolean; onOpenChange: (open: boolean) => void; title: string; children: ReactNode }) {
  const { t } = useLanguage()
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = ref.current
    if (!dialog) return
    if (open && !dialog.open) dialog.showModal()
    else if (!open && dialog.open) dialog.close()
    return () => { if (dialog.open) dialog.close() }
  }, [open])
  return <dialog ref={ref} aria-label={title} className="solid-modal" onCancel={event => { event.preventDefault(); onOpenChange(false) }}>
    <div className="solid-modal-heading"><h2>{title}</h2><button aria-label={t("关闭")} onClick={() => onOpenChange(false)}><X size={19} /></button></div>
    {children}
  </dialog>
}
