import { useLanguage } from '../lib/useLanguage'
import { useEffect, useRef, useState } from 'react'
import { Maximize, Minus, X } from 'lucide-react'
import { GlassAction } from './glass/GlassSurface'
import { controlWindow, isDesktop, prepareWindowDecoration, type WindowAction } from '../lib/ipc'

export function WindowControls({ solid = false, compact = false }: { solid?: boolean; compact?: boolean }) {
  const { t } = useLanguage()
  const [error, setError] = useState(false)
  const operation = useRef(0)
  const [nativeControls, setNativeControls] = useState(false)
  useEffect(() => {
    let disposed = false
    void prepareWindowDecoration().then(mode => {
      if (!disposed) setNativeControls(mode === 'custom' || mode === 'native')
    }).catch(() => { if (!disposed) setError(true) })
    return () => { disposed = true }
  }, [])

  async function run(action: WindowAction) {
    const current = ++operation.current
    setError(false)
    try {
      await controlWindow(action)
    } catch {
      if (operation.current === current) setError(true)
    }
  }

  if (nativeControls) return <span className="native-window-clearance" aria-hidden="true" />
  return <div className="window-controls" aria-label={t("窗口控制")}>
    {error && <span className="window-error" role="status">{t("窗口操作失败，请重试")}</span>}
    <GlassAction solid={solid} aria-label={t("最小化窗口")} disabled={!isDesktop()} onClick={() => void run('minimize')}><Minus size={15} /></GlassAction>
    <GlassAction solid={solid} aria-label={t("切换窗口最大化")} disabled={!isDesktop() || compact} onClick={() => void run('toggleMaximize')}><Maximize size={13} /></GlassAction>
    <GlassAction solid={solid} className="window-close" aria-label={t("关闭窗口")} disabled={!isDesktop()} onClick={() => void run('close')}><X size={16} /></GlassAction>
  </div>
}
