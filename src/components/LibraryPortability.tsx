import { useLanguage } from '../lib/useLanguage'
import { useEffect, useRef, useState } from 'react'
import { Archive, FileDown, RotateCcw } from 'lucide-react'
import * as ipc from '../lib/ipc'
import { GlassAction, GlassModal } from './glass/GlassSurface'

export function LibraryPortability({ solid, playlist }: { solid: boolean; playlist: string | null }) {
  const { t, english } = useLanguage()
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const [pending, setPending] = useState<ipc.BackupSummary | null>(null)
  const [candidate, setCandidate] = useState<{ file: string; summary: ipc.BackupSummary } | null>(null)
  const operation = useRef(0)
  const mounted = useRef(false)
  useEffect(() => {
    mounted.current = true
    const sequence = ++operation.current
    if (ipc.isDesktop()) void ipc.pendingRestore().then(response => {
      if (mounted.current && sequence === operation.current) setPending(response.data)
    }).catch(cause => { if (mounted.current && sequence === operation.current) setError(String(cause)) })
    return () => { mounted.current = false; operation.current++ }
  }, [])
  async function run(work: (valid: () => boolean) => Promise<void>) {
    const sequence = ++operation.current
    const valid = () => mounted.current && sequence === operation.current
    setBusy(true); setError(''); setNotice('')
    try { await work(valid) }
    catch (cause) { if (valid()) setError(String(cause)) }
    finally { if (valid()) setBusy(false) }
  }
  async function exportFile(format: ipc.ExportFormat) {
    // Capture scope when the action starts; changing tabs during the chooser
    // must not silently export a different playlist.
    const scope = playlist
    await run(async valid => {
      const file = await ipc.chooseExportFile(format)
      if (!file || !valid()) return
      await ipc.exportMetadata(file, format, scope)
      if (valid()) setNotice(format === 'json' ? '完整曲库已备份。歌单、红心、屏蔽和播放历史都已保存。' : '当前列表已导出，可用 CSV / M3U 导入入口重新带入曲库。')
    })
  }
  async function inspect() {
    await run(async valid => {
      const file = await ipc.chooseBackupFile()
      if (!file || !valid()) return
      const response = await ipc.inspectBackup(file)
      if (valid()) setCandidate({ file, summary: response.data })
    })
  }
  async function restore() {
    if (!candidate) return
    const { file, summary } = candidate
    await run(async valid => {
      const response = await ipc.stageRestore(file, summary.sha256)
      if (valid()) { setPending(response.data); setCandidate(null) }
    })
  }
  return <details className="library-portability">
    <summary><Archive size={17} /> {t("备份与迁移")} <span>{t("让喜欢的音乐，一直属于你。")}</span></summary>
    <div className="portability-content">
      <p>{t("完整 JSON 保存全部曲库与听歌记录。CSV / M3U8 导出当前歌单、红心列表或全部音乐；音频与账号凭据留在本机。")}</p>
      <div className="portability-actions">
        <GlassAction solid={solid} icon={<Archive />} disabled={busy || !ipc.isDesktop()} onClick={() => void exportFile('json')}>{t("备份完整 JSON")}</GlassAction>
        <GlassAction solid={solid} icon={<RotateCcw />} disabled={busy || !ipc.isDesktop() || !!pending} onClick={() => void inspect()}>{t("从 JSON 恢复")}</GlassAction>
        <GlassAction solid={solid} icon={<FileDown />} disabled={busy || !ipc.isDesktop()} onClick={() => void exportFile('csv')}>{t("导出 CSV")}</GlassAction>
        <GlassAction solid={solid} icon={<FileDown />} disabled={busy || !ipc.isDesktop()} onClick={() => void exportFile('m3u8')}>{t("导出 M3U8")}</GlassAction>
      </div>
      <p className="library-hint">{t("CSV / M3U8 保留曲目信息、顺序、红心和可用音源页。完整恢复历史、屏蔽和推荐反馈请使用 JSON。")}</p>
      {busy && <p role="status">{t("正在处理音乐元数据…")}</p>}
      {notice && <p role="status" className="library-notice">{t(notice)}</p>}
      {error && <p role="alert" className="playback-error">{error}</p>}
      {pending && <div role="status" className="restore-pending"><strong>{english ? 'Ready to restore · ' : '恢复已准备好 · '}{pending.tracks}{english ? ' tracks / ' : ' 首 / '}{pending.playlists}{english ? ' playlists' : ' 个歌单'}</strong><p>{t("请关闭并重新打开 Melo。下次启动会替换曲库，并自动保留恢复前的 JSON 安全备份。重启前的新改动不会合入恢复包。")}</p><button disabled={busy} onClick={() => void run(async valid => { const response = await ipc.pendingRestore(true); if (valid()) { setPending(response.data); setNotice(t('已取消恢复，当前曲库保留。')) } })}>{t("取消待恢复备份")}</button></div>}
    </div>
    <GlassModal solid={solid} open={!!candidate} onOpenChange={open => { if (!open && !busy) setCandidate(null) }} title={t("恢复你的音乐收藏")}>
      <p className="modal-intro">{t("这份备份已通过完整性检查。确认后，下次打开 Melo 会用它替换当前曲库。")}</p>
      {candidate && <dl className="backup-counts">{[[t('曲目'), candidate.summary.tracks], [t('歌单'), candidate.summary.playlists], [t('红心'), candidate.summary.loved], [t('永久屏蔽'), candidate.summary.banned], [t('播放记录'), candidate.summary.history]].map(([label, count]) => <div key={label}><dt>{label}</dt><dd>{count}</dd></div>)}</dl>}
      <p className="modal-intro">{t("当前曲库会先自动备份。音频文件和账号登录不受影响；跨设备的本地音乐路径需自行迁移。")}</p>
      {error && <p role="alert" className="playback-error">{error}</p>}
      <div className="material-options"><GlassAction solid={solid} disabled={busy} onClick={() => setCandidate(null)}>{t("保留当前曲库")}</GlassAction><GlassAction solid={solid} disabled={busy} onClick={() => void restore()}>{t("确认下次启动恢复")}</GlassAction></div>
    </GlassModal>
  </details>
}
