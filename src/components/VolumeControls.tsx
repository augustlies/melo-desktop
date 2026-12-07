import { Volume2, VolumeX } from 'lucide-react'
import { GlassSlider } from './glass/GlassSurface'
import { useLanguage } from '../lib/useLanguage'
import type { VolumeControl } from '../lib/useVolume'

export function VolumeControls({ volume, solid, expanded = false }: { volume: VolumeControl; solid: boolean; expanded?: boolean }) {
  const { t } = useLanguage()
  const label = t(expanded ? '输出音量' : '音量')
  return <div className={`volume-controls ${expanded ? 'volume-expanded' : ''}`}>
    <button type="button" className="icon-button mute-button" aria-label={t(volume.silent ? '取消静音' : '静音')} aria-pressed={volume.silent} title={t(volume.silent ? '取消静音' : '静音')} onClick={volume.toggle}>
      {volume.silent ? <VolumeX size={17} /> : <Volume2 size={17} />}
    </button>
    <div className="volume-slider"><GlassSlider solid={solid} label={label} value={volume.level} onValueChange={volume.change} /></div>
    {expanded && <output aria-live="off">{volume.silent ? t('已静音') : `${volume.level}%`}</output>}
  </div>
}
