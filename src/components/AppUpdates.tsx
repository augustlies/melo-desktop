import { useEffect, useRef, useState } from 'react'
import { GlassAction } from './glass/GlassSurface'
import { getUpdatePreferences, checkForUpdates, installPreparedUpdate, isDesktop, type UpdateStatus } from '../lib/ipc'
import { useLanguage } from '../lib/useLanguage'

const SIX_HOURS = 6 * 60 * 60 * 1000
export function useAppUpdates() {
  const [status, setStatus] = useState<UpdateStatus | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const sequence = useRef(0)
  const enabled = useRef(false)
  const checking = useRef(false)
  // One app-level service owns the timer even when its settings dialog closes.
  async function check(operation: number) {
    if (checking.current || !enabled.current) return
    checking.current = true; setBusy(true); setError('')
    try { const next = await checkForUpdates(); if (operation === sequence.current) setStatus(next) }
    catch (cause) { if (operation === sequence.current) setError(String(cause)) }
    finally { checking.current = false; if (operation === sequence.current) setBusy(false) }
  }
  useEffect(() => {
    if (!isDesktop()) return
    const operation = ++sequence.current
    void getUpdatePreferences().then(next => {
      if (operation !== sequence.current) return
      enabled.current = next.enabled; setStatus(next)
      if (next.enabled) void check(operation)
    }).catch(cause => { if (operation === sequence.current) setError(String(cause)) })
    const timer = window.setInterval(() => { void check(sequence.current) }, SIX_HOURS)
    return () => { sequence.current++; enabled.current = false; window.clearInterval(timer) }
  }, [])
  async function install() {
    setBusy(true); setError('')
    try { await installPreparedUpdate() }
    catch (cause) { setError(String(cause)); setBusy(false) }
  }
  function toggle(next: boolean) {
    const operation = ++sequence.current
    enabled.current = next; setError(''); setBusy(false)
    void getUpdatePreferences(next).then(result => { if (operation !== sequence.current) return; setStatus(result); if (next) void check(operation) })
      .catch(cause => { if (operation === sequence.current) { enabled.current = status?.enabled ?? false; setError(String(cause)) } })
  }
  return { status, busy, error, install, toggle, check: () => check(sequence.current) }
}
type Model = ReturnType<typeof useAppUpdates>
export function UpdateNotice({ solid, updates }: { solid: boolean; updates: Model }) {
  const { t } = useLanguage()
  const { status, busy, install, error } = updates
  return status?.readyVersion ? <div className="update-notice" role="status"><span>{t('新版本已准备好，重启更新')} <small>v{status.readyVersion}</small></span><GlassAction solid={solid} disabled={busy} onClick={() => void install()}>{t('重启更新')}</GlassAction>{error && <span role="alert" className="update-error">{error}</span>}</div> : null
}
export function UpdateSettings({ solid, updates }: { solid: boolean; updates: Model }) {
  const { t } = useLanguage()
  const { status, busy, error, toggle, check } = updates
  return <section className="update-settings" aria-label={t('应用更新')}>
      <h3>{t('应用更新')}</h3>
      <p className="modal-intro">{t('启动时及每 6 小时检查并下载签名更新，安装前由你确认重启。')}</p>
      <label><input type="checkbox" checked={status?.enabled ?? true} disabled={!isDesktop() || !status} onChange={event => toggle(event.target.checked)} />{t('自动下载更新')}</label>
      <GlassAction solid={solid} disabled={!isDesktop() || !status?.enabled || busy} onClick={() => void check()}>{t(busy ? '正在检查更新…' : '立即检查更新')}</GlassAction>
      {error && <p className="update-error" role="status">{error}</p>}
    </section>
}
