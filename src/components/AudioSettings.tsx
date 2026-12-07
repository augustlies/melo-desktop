import { useEffect, useState } from 'react'
import { GlassModal, GlassAction } from './glass/GlassSurface'
import { isDesktop, setNormalization, type Normalization } from '../lib/ipc'
import { useLanguage } from '../lib/useLanguage'
import { SleepTimer, type SleepTimerState } from './SleepTimer'
import { VolumeControls } from './VolumeControls'
import type { VolumeControl } from '../lib/useVolume'

export function AudioSettings({ solid, open, onOpenChange, volume, sleepTimer }: { solid: boolean; open: boolean; onOpenChange: (open: boolean) => void; volume: VolumeControl; sleepTimer: SleepTimerState }) {
  const { t } = useLanguage()
  const [mode, setMode] = useState<Normalization>(() => localStorage.getItem('melo-normalization') === 'off' ? 'off' : 'track')
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    localStorage.setItem('melo-normalization', mode)
    if (!isDesktop()) return
    let cancelled = false
    setError(null)
    void setNormalization(mode).then(ack => { if (!cancelled && !ack.accepted) setError(ack.error || t('播放命令未能执行')) })
      .catch(cause => { if (!cancelled) setError(String(cause)) })
    return () => { cancelled = true }
  }, [mode])
  return <GlassModal solid={solid} open={open} onOpenChange={onOpenChange} title={t('音频设置')}>
    <div className="audio-volume-heading"><strong>{t('输出音量')}</strong><span>{t('记住音量与静音状态')}</span></div>
    <VolumeControls volume={volume} solid={solid} expanded />
    {volume.error && <p role="alert">{volume.error} <button onClick={volume.retry}>{t('重试')}</button></p>}
    <p className="modal-intro">{t('优先使用本地 ReplayGain / R128 标签；无标签时测量至 −18 LUFS，并保留峰值余量。')}</p>
    <div className="theme-options" role="group" aria-label={t('曲目响度均衡')}>
      <GlassAction solid={solid} aria-pressed={mode === 'track'} onClick={() => setMode('track')}>{t('曲目响度均衡')}</GlassAction>
      <GlassAction solid={solid} aria-pressed={mode === 'off'} onClick={() => setMode('off')}>{t('关闭响度均衡')}</GlassAction>
    </div>
    <p className="modal-intro">{t('本地队列自动预解码下一首；准备完成后无间隙衔接。在线音源继续按需加载。')}</p>
    {error && <p role="alert">{error}</p>}
    <SleepTimer solid={solid} status={sleepTimer} open={open} />
  </GlassModal>
}
