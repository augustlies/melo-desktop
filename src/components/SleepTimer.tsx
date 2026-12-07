import { useEffect, useRef, useState } from 'react'
import { Timer } from 'lucide-react'
import { GlassAction } from './glass/GlassSurface'
import { isDesktop, setSleepTimer, type SleepTimerStatus } from '../lib/ipc'
import { useLanguage } from '../lib/useLanguage'

export type SleepTimerState = (SleepTimerStatus & { at: number }) | null

/** Only this small panel refreshes the countdown; playback's clock stays outside React. */
export function SleepTimer({ solid, status, open }: { solid: boolean; status: SleepTimerState; open: boolean }) {
  const { t } = useLanguage()
  const [now, setNow] = useState(() => performance.now())
  const [minutes, setMinutes] = useState('30')
  const [error, setError] = useState<string | null>(null)
  const operation = useRef(0)
  const mounted = useRef(false)
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; operation.current++ } }, [])
  useEffect(() => {
    if (!open || status?.remainingMs == null) return
    setNow(performance.now())
    const timer = window.setInterval(() => setNow(performance.now()), 1000)
    return () => clearInterval(timer)
  }, [open, status])
  async function change(value: number | null) {
    const sequence = ++operation.current
    setError(null)
    try {
      const ack = await setSleepTimer(value)
      if (!ack.accepted) throw new Error(ack.error || t('播放命令未能执行'))
    } catch (cause) {
      if (mounted.current && sequence === operation.current) setError(String(cause))
    }
  }
  const remaining = status?.remainingMs == null ? null : Math.max(0, Math.ceil((status.remainingMs - Math.max(0, now - status.at)) / 1000))
  const valid = /^\d+$/.test(minutes) && Number(minutes) >= 1 && Number(minutes) <= 180
  return <section className="sleep-timer" aria-label={t('睡眠定时')}>
    <div className="sleep-timer-heading"><Timer size={19} /><strong>{t('睡眠定时')}</strong>
      <span role="status" aria-live={remaining === null ? 'polite' : 'off'}>{remaining === null ? t(status?.expired ? '已到时间，音乐已暂停' : '未开启') : `${Math.floor(remaining / 60)}:${String(remaining % 60).padStart(2, '0')} · ${t('后暂停')}`}</span>
    </div>
    <p className="modal-intro">{t('到时间暂停，保留播放位置。暂停期间也会计时，退出应用后取消。')}</p>
    <div className="sleep-timer-presets" role="group" aria-label={t('选择定时时长')}>
      {[15, 30, 45, 60].map(value => <GlassAction solid={solid} key={value} disabled={!isDesktop()} onClick={() => void change(value)}>{value} {t('分钟')}</GlassAction>)}
    </div>
    <form className="sleep-timer-custom" onSubmit={event => { event.preventDefault(); if (valid && isDesktop()) void change(Number(minutes)) }}>
      <label>{t('自定分钟')}<input type="number" min="1" max="180" step="1" value={minutes} disabled={!isDesktop()} onChange={event => setMinutes(event.target.value)} /></label>
      <GlassAction solid={solid} type="submit" disabled={!isDesktop() || !valid}>{t('开始定时')}</GlassAction>
      <GlassAction solid={solid} type="button" disabled={!isDesktop() || remaining === null} onClick={() => void change(null)}>{t('取消定时')}</GlassAction>
    </form>
    {!isDesktop() && <p className="modal-intro">{t('请在桌面应用中使用睡眠定时。')}</p>}
    {error && <p role="alert">{error}</p>}
  </section>
}
