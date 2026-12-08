import { useLanguage } from '../lib/useLanguage'
import { GlassModal } from './glass/GlassSurface'

const rows = [
  ['播放 / 暂停', ['Space']],
  ['后退 / 前进 5 秒', ['←', '→']],
  ['上一首 / 下一首', ['Ctrl / ⌘', '← / →']],
  ['音量减 / 加 5%', ['↓', '↑']],
  ['静音 / 取消静音', ['M']],
  ['搜索音乐', ['Ctrl / ⌘', 'K']],
  ['打开 / 收起歌词', ['L']],
  ['播放队列', ['Q']],
  ['打开设置', ['Ctrl / ⌘', ',']],
  ['键盘快捷键', ['Ctrl / ⌘', '/']],
] as const

export function KeyboardHelp({ solid, open, onOpenChange, enabled, onEnabledChange }: {
  solid: boolean; open: boolean; onOpenChange: (open: boolean) => void
  enabled: boolean; onEnabledChange: (enabled: boolean) => void
}) {
  const { t } = useLanguage()
  return <GlassModal solid={solid} open={open} onOpenChange={onOpenChange} title={t('键盘快捷键')}>
    <p className="modal-intro">{t('手指留在键盘上，让音乐继续。')}</p>
    <dl className="keyboard-shortcuts">{rows.map(([label, keys]) => <div key={label}>
      <dt>{t(label)}</dt><dd>{keys.map(key => <kbd key={key}>{key === 'Space' ? t('空格') : key}</kbd>)}</dd>
    </div>)}</dl>
    <label className="keyboard-preference"><input type="checkbox" checked={enabled} onChange={event => onEnabledChange(event.target.checked)} />{t('启用播放器快捷键')}</label>
    <p className="modal-intro">{t('仅在 Melo 窗口内生效。输入文字、操作控件或打开弹窗时暂停；Esc 关闭弹窗。系统媒体键不受此开关影响。')}</p>
  </GlassModal>
}
