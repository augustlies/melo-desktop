import { useLanguage } from '../lib/useLanguage'
import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { Download, FolderOpen, Link, Search, Upload, CheckSquare, X } from 'lucide-react'
import * as ipc from '../lib/ipc'
import { LibraryPortability } from '../components/LibraryPortability'
import { TrackList } from '../components/TrackList'
import { GlassAction } from '../components/glass/GlassSurface'
import type { PlayableTrack } from '../lib/usePlayer'
import { useNativeFileDrop } from '../lib/useNativeFileDrop'
import './LibraryPage.css'

export function libraryPlayable(track: ipc.LibraryTrack, i = 0): PlayableTrack {
  return { key: track.id, libraryId: track.id, title: track.title, artist: track.artist || '未知艺人', album: track.album || undefined, durationMs: track.durationMs, loved: track.loved, matchStatus: track.matchStatus, art: ['art-sunset', 'art-city', 'art-ocean', 'art-flower'][i % 4] }
}
export function LibraryPage({ solid, currentKey, onSelect, onQueue, previewTracks, onLove, revision = 0, initialPlaylist = null, suspended = false }: {
  solid: boolean; currentKey: string; onSelect: (track: PlayableTrack) => void
  onQueue: (tracks: PlayableTrack[]) => void; previewTracks: PlayableTrack[]
  onLove?: (track: PlayableTrack, loved: boolean) => void; revision?: number; initialPlaylist?: string | null; suspended?: boolean
}) {
  const { t } = useLanguage()
  const [data, setData] = useState<ipc.LibraryData>({ playlists: [], tracks: [] })
  const [playlist, setPlaylist] = useState<string | null>(initialPlaylist)
  const [url, setUrl] = useState('')
  const [query, setQuery] = useState('')
  const [busy, setBusy] = useState(false)
  const [loading, setLoading] = useState(false)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const [progress, setProgress] = useState<ipc.MatchProgress | null>(null)
  const [localProgress, setLocalProgress] = useState<ipc.LocalImportProgress | null>(null)
  const [localBusy, setLocalBusy] = useState(false)
  const [localCancelling, setLocalCancelling] = useState(false)
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set())
  const [batchBusy, setBatchBusy] = useState(false)
  const writing = useRef(false)
  const selectionRevision = useRef(0)
  const loveCallback = useRef(onLove); loveCallback.current = onLove
  const importBusy = useRef(false)
  const localOperation = useRef(0)
  const localImportId = useRef(0)
  const operation = useRef(0)
  const readOperation = useRef(0)
  const matchId = useRef(0)
  const mounted = useRef(false)
  const selected = useRef(playlist); selected.current = playlist
  useEffect(() => { clearSelection() }, [playlist, query])
  async function refresh(id = selected.current) {
    if (!ipc.isDesktop()) return
    const sequence = ++readOperation.current; setLoading(true)
    try {
      const response = await ipc.readLibrary(id)
      if (mounted.current && sequence === readOperation.current) setData(response.data)
    } catch (cause) { if (mounted.current && sequence === readOperation.current) setError(String(cause)) }
    finally { if (mounted.current && sequence === readOperation.current) setLoading(false) }
  }
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; operation.current++; localOperation.current++; readOperation.current++ } }, [])
  useEffect(() => { void refresh(playlist) }, [playlist, revision]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    let disposed = false; let unlisten: (() => void) | null = null
    let localUnlisten: (() => void) | null = null
    void ipc.onLocalImportProgress(event => {
      if (!disposed && localImportId.current > 0 && event.requestId === localImportId.current) setLocalProgress(event)
    }).then(dispose => { if (disposed) dispose?.(); else localUnlisten = dispose }).catch(cause => { if (!disposed) setError(String(cause)) })
    void ipc.onMatchProgress(event => {
      if (disposed || event.requestId < matchId.current) return
      matchId.current = event.requestId; setProgress(event)
      if (!event.running) void refresh()
    }).then(dispose => { if (disposed) dispose?.(); else unlisten = dispose }).catch(cause => { if (!disposed) setError(String(cause)) })
    return () => { disposed = true; unlisten?.(); localUnlisten?.() }
  }, []) // eslint-disable-line react-hooks/exhaustive-deps
  async function startMatch() {
    setError('')
    const task = ipc.beginBackgroundMatch(); matchId.current = task.requestId
    try { await task.result } catch (cause) { if (mounted.current) setError(String(cause)) }
  }
  async function importLocal(paths?: string[]) {
    if (importBusy.current) return
    importBusy.current = true
    const id = ++localOperation.current
    setLocalProgress(null); setLocalBusy(true); setLocalCancelling(false); setError(''); setNotice('')
    try {
      let files: string[]
      if (paths) files = paths
      else { const folder = await ipc.chooseLocalImportFolder(); files = folder ? [folder] : [] }
      if (!files.length || !mounted.current || id !== localOperation.current) return
      const task = ipc.beginLocalLibraryImport(files)
      localImportId.current = task.requestId
      const response = await task.result
      if (!mounted.current || id !== localOperation.current || task.requestId !== localImportId.current) return
      setNotice(t(`已导入 ${response.data.tracks} 首本地音乐${response.data.skipped ? `，跳过 ${response.data.skipped} 个无法读取的文件` : ''}。`, `Imported ${response.data.tracks} local tracks${response.data.skipped ? `; skipped ${response.data.skipped} unreadable files` : ''}.`))
      setPlaylist(response.data.playlistId); await refresh(response.data.playlistId)
    } catch (cause) {
      if (mounted.current && id === localOperation.current) {
        if (String(cause).startsWith('操作已取消')) setNotice(t('已取消本地导入，曲库未改动。', 'Local import cancelled; your library was not changed.'))
        else setError(String(cause))
      }
    } finally {
      if (mounted.current && id === localOperation.current) {
        importBusy.current = false; localImportId.current = 0; setLocalBusy(false); setLocalCancelling(false); setLocalProgress(null)
      }
    }
  }
  async function cancelLocal() {
    const id = localOperation.current
    const requestId = localImportId.current
    if (!requestId || localCancelling) return
    setLocalCancelling(true)
    try { await ipc.cancelLocalImport(requestId) }
    catch (cause) {
      if (mounted.current && id === localOperation.current && requestId === localImportId.current) {
        setError(String(cause)); setLocalCancelling(false)
      }
    }
    // The import result decides whether cancellation won the race with commit.
  }
  async function importList(kind: 'file' | 'url') {
    if (importBusy.current) return
    importBusy.current = true
    const sequence = ++operation.current; setBusy(true); setError(''); setNotice('')
    try {
      let response: ipc.LibraryResponse<ipc.ImportSummary>
      if (kind === 'file') {
        const file = await ipc.choosePlaylistFile()
        if (!file || !mounted.current || sequence !== operation.current) return
        response = await ipc.importPlaylistFile(file)
      } else response = await ipc.importPlaylistUrl(url.trim())
      if (!mounted.current || sequence !== operation.current) return
      setNotice(t(`已保存 ${response.data.tracks} 首曲目。点播时自动寻找音源。`, `Saved ${response.data.tracks} tracks. Sources are matched when played.`))
      setPlaylist(response.data.playlistId); setUrl(''); await refresh(response.data.playlistId)
      // Do not automatically hit online providers for every CSV import. The
      // listener is already installed when the user enables silent filling.
    } catch (cause) { if (mounted.current && sequence === operation.current) setError(String(cause)) }
    finally { if (mounted.current && sequence === operation.current) { importBusy.current = false; setBusy(false) } }
  }
  const dragging = useNativeFileDrop(paths => { void importLocal(paths) }, setError, busy || localBusy || suspended)
  const tracks = ipc.isDesktop() ? data.tracks.map(libraryPlayable) : playlist === 'recent' ? [] : previewTracks
  const filtered = tracks.filter(track => `${track.title} ${track.artist}`.toLowerCase().includes(query.trim().toLowerCase()))
  const selectedTracks = filtered.filter(track => selectedKeys.has(track.key))
  const allSelected = filtered.length > 0 && selectedTracks.length === Math.min(filtered.length, 2000)
  function toggleSelected(track: PlayableTrack) {
    selectionRevision.current++
    setSelectedKeys(previous => { const next = new Set(previous); if (next.has(track.key)) next.delete(track.key); else if (next.size < 2000) next.add(track.key); return next })
  }
  function clearSelection() { selectionRevision.current++; setSelectedKeys(new Set()) }
  function selectAll() {
    selectionRevision.current++
    setSelectedKeys(allSelected ? new Set() : new Set(filtered.slice(0, 2000).map(track => track.key)))
  }
  async function batchLove(loved: boolean) {
    if (writing.current) return
    const affected = selectedTracks.filter(track => track.libraryId)
    const ids = affected.map(track => track.libraryId!)
    if (!ids.length) return
    const selection = selectionRevision.current
    const context = selected.current
    writing.current = true; readOperation.current++; setLoading(false)
    setBatchBusy(true); setError(''); setNotice('')
    try {
      await ipc.loveTracks(ids, loved)
      if (!mounted.current) return
      readOperation.current++; setLoading(false)
      const affectedIds = new Set(ids)
      setData(previous => ({ ...previous, tracks: previous.tracks.filter(row => selected.current !== 'loved' || loved || !affectedIds.has(row.id)).map(row => affectedIds.has(row.id) ? { ...row, loved } : row) }))
      affected.forEach(track => loveCallback.current?.(track, loved))
      setNotice(t(`已${loved ? '喜欢' : '取消喜欢'} ${ids.length} 首曲目。`, `${loved ? 'Liked' : 'Unliked'} ${ids.length} tracks.`))
      if (selection === selectionRevision.current) clearSelection()
      if (selected.current !== context) void refresh()
    } catch (cause) { if (mounted.current) setError(String(cause)) }
    finally { writing.current = false; if (mounted.current) setBatchBusy(false) }
  }
  async function like(track: PlayableTrack) {
    if (!track.libraryId || writing.current) return
    const context = selected.current
    writing.current = true; readOperation.current++; setLoading(false); setBatchBusy(true)
    try {
      const loved = !track.loved; await ipc.loveTrack(track.libraryId, loved)
      if (mounted.current) {
        readOperation.current++; setLoading(false)
        loveCallback.current?.(track, loved)
        setData(previous => ({ ...previous, tracks: previous.tracks.filter(row => selected.current !== 'loved' || loved || row.id !== track.libraryId).map(row => row.id === track.libraryId ? { ...row, loved } : row) }))
        if (selected.current !== context) void refresh()
      }
    } catch (cause) { if (mounted.current) setError(String(cause)) }
    finally { writing.current = false; if (mounted.current) setBatchBusy(false) }
  }
  return <section className="library-page" onDragOver={event => event.preventDefault()} onDrop={event => event.preventDefault()}>
    {dragging && createPortal(<div className="library-drop-overlay" role="status"><FolderOpen size={36} aria-hidden="true" /><strong>{t('松开，带入你的音乐')}</strong><span>{t('支持音乐文件和文件夹，不会打断当前播放。')}</span></div>, document.body)}
    <div className="eyebrow"><span className="eyebrow-line" /> KEEP WHAT MOVES YOU</div>
    <div className="library-heading"><div><h1>{playlist === 'recent' ? t('最近播放') : <>{t("你的音乐，")}<em>{t("在这里。")}</em></>}</h1><p>{playlist === 'recent' ? t('听过的旋律，按最近聆听排序。最多显示 2,000 首不同的歌。', 'Find what you listened to, newest first. Up to 2,000 distinct tracks.') : t(ipc.isDesktop() ? '拖入音乐文件或文件夹，留在自己的曲库。' : '从任何地方带来，留在自己的曲库。')}</p></div><div className="library-import-actions"><GlassAction solid={solid} icon={<Download />} disabled={!ipc.isDesktop() || busy || localBusy} onClick={() => void importList('file')}>{t("导入 CSV / M3U")}</GlassAction><GlassAction solid={solid} icon={<Upload />} disabled={!ipc.isDesktop() || busy || localBusy} onClick={() => void importLocal()}>{t("导入本地文件夹")}</GlassAction></div></div>
    <form className="playlist-import" onSubmit={event => { event.preventDefault(); if (!localBusy) void importList('url') }}><Link size={18} /><input aria-label={t("歌单链接")} placeholder={t("粘贴 Spotify / YouTube 歌单或 B 站收藏夹链接")} value={url} onChange={event => setUrl(event.target.value)} disabled={busy || localBusy || !ipc.isDesktop()} /><button disabled={busy || localBusy || !ipc.isDesktop() || !url.trim()}>{busy ? t('正在读取歌单…') : t('带入曲库')}</button></form>
    <p className="library-hint">{t("Spotify 链接需先在「账号」连接自己的 Client ID；也可从文件迁入。原有红心、屏蔽和播放记录会保留。")}</p>
    <LibraryPortability solid={solid} playlist={playlist} />
    {notice && <p role="status" className="library-notice">{t(notice)}</p>}{error && <p role="alert" className="playback-error">{error}</p>}
    {!ipc.isDesktop() && <p className="empty-note">{t("当前为界面预览。在桌面应用中导入并保存你的歌单。")}</p>}
    <div className="playlist-tabs" aria-label={t("曲库歌单")}><button aria-pressed={playlist === null} onClick={() => setPlaylist(null)}>{t("全部音乐")}</button><button aria-pressed={playlist === 'loved'} onClick={() => setPlaylist('loved')}>{t("我喜欢的")}</button>{initialPlaylist === 'recent' && <button aria-pressed={playlist === 'recent'} onClick={() => setPlaylist('recent')}>{t('最近播放')}</button>}{data.playlists.map(list => <button key={list.id} aria-pressed={playlist === list.id} onClick={() => setPlaylist(list.id)}>{list.name}<small>{list.count}</small></button>)}</div>
    <div className="library-tools"><label><Search size={17} /><input aria-label={t("筛选曲库")} placeholder={t("在这些旋律中寻找")} value={query} onChange={event => setQuery(event.target.value)} /></label><span>{filtered.length} {t('首')}</span><button disabled={!ipc.isDesktop()} onClick={() => void refresh()}>{t("刷新")}</button><button disabled={!ipc.isDesktop() || progress?.running} onClick={() => void startMatch()}>{t("后台补齐音源")}</button>{progress?.running && <button onClick={() => void ipc.cancelBackgroundMatch().catch(cause => setError(String(cause)))}>{t("停止补齐")}</button>}</div>
    <div className="selection-toolbar" role="group" aria-label={t('曲库批量操作', 'Library selection actions')}>
      <button aria-pressed={allSelected} disabled={!filtered.length || loading} onClick={selectAll}><CheckSquare size={15} />{allSelected ? t('取消全选', 'Clear all') : filtered.length > 2000 ? t('选择前 2,000 首', 'Select first 2,000') : t('全选当前结果', 'Select all results')}</button>
      {selectedTracks.length > 0 && <>
        <span role="status">{t(`已选 ${selectedTracks.length} 首`, `${selectedTracks.length} selected`)}</span>
        <button disabled={batchBusy || !ipc.isDesktop()} onClick={() => void batchLove(true)}>{t('批量喜欢', 'Like selected')}</button>
        <button disabled={batchBusy || !ipc.isDesktop()} onClick={() => void batchLove(false)}>{t('取消喜欢', 'Unlike selected')}</button>
        <button aria-label={t('清除选择', 'Clear selection')} onClick={clearSelection}><X size={15} /></button>
        <button onClick={() => { onQueue(selectedTracks); onSelect(selectedTracks[0]); clearSelection() }}>{t('播放选中', 'Play selected')}</button>
      </>}
    </div>
    {localBusy && localProgress && <p className="library-hint" role="status">{localCancelling ? t('正在停止导入…', 'Stopping import…') : localProgress.processed === 0 ? t(`正在扫描文件夹 · 已发现 ${localProgress.discovered} 首`, `Scanning folder · ${localProgress.discovered} tracks found`) : t(`本地导入中 · 已处理 ${localProgress.processed} / ${localProgress.discovered} 首`, `Importing local music · ${localProgress.processed} / ${localProgress.discovered}`)} <button className="inline-cancel" disabled={localCancelling} onClick={() => void cancelLocal()}>{t('停止导入', 'Stop import')}</button></p>}
    {progress && <p className="library-hint" role="status">{progress.running ? t('静默匹配中') : t('本次补齐已结束')} · {progress.completed} / {progress.total}{t('（未找到的曲目仍可在点播时重试）')}</p>}
    {loading && <p role="status" className="library-hint">{t("正在读取曲库…")}</p>}
    {!loading && !tracks.length && <div className="library-empty"><FolderOpen size={36} /><h2>{playlist === 'recent' ? t('还没有最近播放', 'No recent listening yet') : t("把喜欢的音乐带过来")}</h2><p>{playlist === 'recent' ? t('播放曲库中的音乐后，会在这里留下记录。', 'Play something from your library to find it here later.') : t("导入歌单后即可浏览、收藏与播放。音源会在点播时匹配。")}</p></div>}
    <TrackList tracks={filtered} currentKey={currentKey} liked={false} selectable likeDisabled={batchBusy} selectedKeys={selectedKeys} onToggleSelect={toggleSelected} onLike={track => void like(track)} onSelect={track => { onQueue(tracks); onSelect(track) }} />
  </section>
}
