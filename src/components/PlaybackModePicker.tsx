import { ListMusic, Repeat, Repeat1 } from 'lucide-react'
import { useLanguage } from '../lib/useLanguage'
import type { PlaybackMode } from '../lib/playbackOrder'
import './PlaybackModePicker.css'

export function PlaybackModePicker({ value, onChange }: { value: PlaybackMode; onChange: (value: PlaybackMode) => void }) {
  const { t } = useLanguage()
  return <fieldset className="playback-mode-picker">
    <legend>{t('播放模式', 'Playback mode')}</legend>
    <div className="playback-mode-options">
      {([
        ['sequence', '顺序播放', 'In order', ListMusic],
        ['repeat-all', '列表循环', 'Repeat queue', Repeat],
        ['repeat-one', '单曲循环', 'Repeat one', Repeat1],
      ] as const).map(([mode, zh, en, Icon]) => <label key={mode}>
        <input type="radio" name="playback-mode" value={mode} checked={value === mode} onChange={() => onChange(mode)} />
        <span><Icon size={15} aria-hidden="true" />{t(zh, en)}</span>
      </label>)}
    </div>
    <p>{value === 'sequence' ? t('播完队列就停下，留一点安静。', 'Stop when the queue ends.') : value === 'repeat-all' ? t('播完最后一首，再从头听起。', 'Start again after the last track.') : t('让这一首继续。上一首 / 下一首仍可切歌。', 'Keep this track on repeat. Previous / Next still changes tracks.')}</p>
  </fieldset>
}
