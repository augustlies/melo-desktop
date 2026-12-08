import { useLanguage } from './lib/useLanguage'
import { useEffect, useRef, useState, type CSSProperties } from 'react'
import {
  Disc3, Heart, Home, Library, ListMusic, MoreHorizontal,
  Pause, Play, Plus, Search, SkipBack, SkipForward, SlidersHorizontal,
  Waves, FolderOpen, Settings, Mic2, ChevronDown, ChevronUp,
  PictureInPicture2, Maximize2, Pin, UserRound,
} from 'lucide-react'
import './App.css'
import { LibraryPage, libraryPlayable } from './pages/LibraryPage'
import { Recommendations } from './pages/Recommendations'
import { AccountsPage } from './pages/AccountsPage'
import { GlassPlayButton } from './components/glass/GlassPlayButton'
import { WindowControls } from './components/WindowControls'
import { useAppearance } from './lib/useAppearance'
import { useScrollingEffects } from './lib/useScrollingEffects'
import { useArtworkPalette } from './lib/useArtworkPalette'
import { SpeedDial } from './components/SpeedDial'
import { GlassAction, GlassModal, GlassNavItem, GlassSurface } from './components/glass/GlassSurface'
import { TrackList } from './components/TrackList'
import { QueueEditor } from './components/QueueEditor'
import { PlaybackModePicker } from './components/PlaybackModePicker'
import { nextInQueue, readPlaybackMode, savePlaybackMode, type PlaybackMode } from './lib/playbackOrder'
import { LyricsPage } from './components/lyrics/LyricsPage'
import { PlaybackTimeline } from './components/PlaybackTimeline'
import { useAppUpdates, UpdateNotice, UpdateSettings } from './components/AppUpdates'
import { AudioSettings } from './components/AudioSettings'
import { VolumeControls } from './components/VolumeControls'
import { KeyboardHelp } from './components/KeyboardHelp'
import { useKeyboardShortcuts } from './lib/useKeyboardShortcuts'
import { useVolume } from './lib/useVolume'
import { readPlaybackMemory } from './lib/playbackMemory'
import { usePlaybackMemory } from './lib/usePlaybackMemory'
import { usePlayer, type PlayableTrack } from './lib/usePlayer'
import { useMusicSearch } from './lib/useMusicSearch'
import { useMiniPlayer } from './lib/useMiniPlayer'
import { SearchPage } from './pages/SearchPage'
import { chooseAudioFiles, importLocalLibrary, readLibrary, isDesktop, loveTrack, stop } from './lib/ipc'

const demoTracks = [
  { title: 'Sunset Lover', artist: 'Petit Biscuit', album: 'Presence', time: '3:57', art: 'art-sunset' },
  { title: 'Sweet Disposition', artist: 'The Temper Trap', album: 'Conditions', time: '3:54', art: 'art-city' },
  { title: 'A Walk', artist: 'Tycho', album: 'Dive', time: '5:16', art: 'art-ocean' },
  { title: 'Plastic Love', artist: 'Mariya Takeuchi', album: 'Variety', time: '4:54', art: 'art-flower' },
]

export default function App() {
  const [shell, setShell] = useState<HTMLElement | null>(null)
  const { english, t, toggleLanguage } = useLanguage()
  useEffect(() => { document.documentElement.lang = english ? 'en' : 'zh-CN' }, [english])
  const updates = useAppUpdates()
  const [remembered] = useState(readPlaybackMemory)
  const player = usePlayer(remembered)
  const [playbackMode, setPlaybackMode] = useState(readPlaybackMode)
  const playbackModeRef = useRef(playbackMode); playbackModeRef.current = playbackMode
  const volume = useVolume()
  const mini = useMiniPlayer()
  const miniEntry = useRef<HTMLButtonElement>(null)
  const miniReturn = useRef<HTMLButtonElement>(null)
  const { playing } = player
  const [tracks, setTracks] = useState<PlayableTrack[]>(() => remembered?.queue || demoTracks.map((track, i) => ({ ...track, key: String(i), durationMs: [237000, 234000, 316000, 294000][i] })))
  const memory = usePlaybackMemory(player, tracks)
  const [queueOpen, setQueueOpen] = useState(false)
  const [audioOpen, setAudioOpen] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [keyboardOpen, setKeyboardOpen] = useState(false)
  const searchInput = useRef<HTMLInputElement>(null)
  const focusSearch = useRef(false)
  const musicSearch = useMusicSearch()
  const [localError, setLocalError] = useState<string | null>(null)
  const importOperation = useRef(0)
  const likeOperation = useRef(0)
  const current = player.current || tracks[0] || { ...demoTracks[0], key: '0' }
  const currentRef = useRef(current); currentRef.current = current
  const queueRef = useRef(tracks); queueRef.current = tracks
  const artFiles: Record<string, string> = { 'art-sunset': 'dusk', 'art-city': 'city', 'art-flower': 'bloom', 'art-ocean': 'tide' }
  const artwork = `/artwork/${artFiles[current.art] || 'dusk'}.svg`

  useArtworkPalette(artwork, shell)
  useScrollingEffects(shell)

  function skip(direction: number, automatic = false) {
    const queue = queueRef.current
    const active = currentRef.current
    const next = nextInQueue(queue, active, playbackModeRef.current, direction, automatic)
    if (next) void player.select(next)
  }
  function changePlaybackMode(mode: PlaybackMode) {
    if (mode === playbackModeRef.current) return
    // Fence old speculative PCM and deferred OS controls before React commits.
    player.queueNext(null)
    playbackModeRef.current = mode
    setPlaybackMode(mode)
    savePlaybackMode(mode)
  }
  function editQueue(queue: PlayableTrack[]) {
    // Fence a pending transition before React commits the new visible order.
    player.queueNext(null)
    queueRef.current = queue
    setTracks(queue)
  }
  function removeBanned(track: PlayableTrack) {
    const queue = queueRef.current
    const index = queue.findIndex(item => item.key === track.key)
    setTracks(previous => previous.filter(item => item.key !== track.key))
    if (currentRef.current.key !== track.key) return
    const next = queue.slice(index + 1).find(item => item.key !== track.key) || queue.find(item => item.key !== track.key)
    if (next) void player.select(next)
    else void stop().catch(cause => setLocalError(String(cause)))
  }
  player.onFinished.current = () => skip(1, true)
  player.onSkip.current = direction => skip(direction)
  useEffect(() => {
    if (!player.current || player.loading) return
    const next = nextInQueue(tracks, player.current, playbackMode)
    player.queueNext(next)
    // Queue preparation is tied to identities/readiness, never the playback clock.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tracks, player.current, player.loading, playbackMode])
  useEffect(() => () => { importOperation.current++ }, [])

  async function importLocal() {
    const operation = ++importOperation.current
    setLocalError(null)
    try {
      const paths = await chooseAudioFiles()
      if (operation !== importOperation.current) return
      if (!paths.length) return
      const summary = await importLocalLibrary(paths)
      const library = await readLibrary(summary.data.playlistId)
      if (operation !== importOperation.current) return
      const imported = library.data.tracks.map(libraryPlayable)
      if (!imported.length) return
      setTracks(previous => [...previous.filter(track => !imported.some(item => item.key === track.key)), ...imported])
      setActive('曲库')
      void player.select(imported[0])
    } catch (cause) { if (operation === importOperation.current) setLocalError(String(cause)) }
  }
  const [active, setActive] = useState('首页')
  const immersive = active === '正在播放'
  const returnView = useRef('首页')
  const expandButton = useRef<HTMLButtonElement>(null)
  const collapseButton = useRef<HTMLButtonElement>(null)
  function openNowPlaying() {
    returnView.current = active
    setActive('正在播放')
  }
  function closeNowPlaying() {
    setActive(returnView.current)
    requestAnimationFrame(() => expandButton.current?.focus())
  }
  async function exitMini(next?: () => void) {
    if (!await mini.change('exit')) return
    if (next) next()
    else requestAnimationFrame(() => miniEntry.current?.focus())
  }
  function fullWindowAction(action: () => void) {
    if (mini.mini) void exitMini(action)
    else action()
  }
  useEffect(() => {
    if (!mini.mini) return
    miniReturn.current?.focus()
    function restore(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || document.querySelector('dialog[open]')) return
      event.preventDefault()
      void exitMini()
    }
    window.addEventListener('keydown', restore)
    return () => window.removeEventListener('keydown', restore)
    // The listener reads no playback state. The operation ref rejects duplicates.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mini.mini])
  useEffect(() => {
    if (!immersive || mini.mini) return
    collapseButton.current?.focus()
    function collapse(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || document.querySelector('dialog[open]')) return
      event.preventDefault()
      closeNowPlaying()
    }
    window.addEventListener('keydown', collapse)
    return () => window.removeEventListener('keydown', collapse)
  }, [immersive, mini.mini])
  useEffect(() => {
    if (!mini.mini && active === '搜索' && focusSearch.current) {
      searchInput.current?.focus()
      searchInput.current?.select()
      focusSearch.current = false
    }
  }, [active, mini.mini])
  const contentScroll = useRef<HTMLDivElement>(null)
  const [libraryFilter, setLibraryFilter] = useState<string | null>(null)
  useEffect(() => { if (contentScroll.current) contentScroll.current.scrollTop = 0 }, [active, libraryFilter])
  const [libraryRevision, setLibraryRevision] = useState(0)
  const [liked, setLiked] = useState(false)
  const { solid, reducedEffects, toggleAppearance } = useAppearance()
  useEffect(() => { likeOperation.current++; setLiked(current.loved ?? false) }, [current.key, current.loved])
  async function likeCurrent() {
    const operation = ++likeOperation.current
    const next = !liked
    try {
      if (current.libraryId) await loveTrack(current.libraryId, next)
      if (operation === likeOperation.current) { setLiked(next); if (current.libraryId) setLibraryRevision(value => value + 1) }
    } catch (cause) { if (operation === likeOperation.current) setLocalError(String(cause)) }
  }

  function seekRelative(delta: number) {
    if (player.loading || (isDesktop() && !player.current)) return
    const anchor = player.clock.current
    const position = anchor.positionMs + (anchor.playing ? performance.now() - anchor.at : 0)
    player.seek(position + delta)
  }
  const keyboard = useKeyboardShortcuts({
    toggle: player.toggle,
    back: () => seekRelative(-5000), forward: () => seekRelative(5000),
    previous: () => skip(-1), next: () => skip(1),
    quieter: () => volume.adjust(-5), louder: () => volume.adjust(5), mute: volume.toggle,
    search: () => fullWindowAction(() => {
      focusSearch.current = true
      setActive('搜索')
      // A native restore can commit before this continuation. Focus after the
      // next paint even when Search was already active and no page state changes.
      requestAnimationFrame(() => {
        searchInput.current?.focus(); searchInput.current?.select()
        focusSearch.current = false
      })
    }),
    lyrics: () => fullWindowAction(() => setActive(active === '歌词' ? '首页' : '歌词')),
    queue: () => fullWindowAction(() => setQueueOpen(true)), help: () => fullWindowAction(() => setKeyboardOpen(true)),
  })

  // App-level commands work even when player shortcuts are off or a field has focus.
  useEffect(() => {
    function command(event: KeyboardEvent) {
      if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.isComposing) return
      if (event.key !== ',' && event.key !== '/') return
      if (document.querySelector('dialog[open]')) return
      event.preventDefault()
      if (mini.mini) return
      if (event.key === ',') setSettingsOpen(true)
      else setKeyboardOpen(true)
    }
    window.addEventListener('keydown', command)
    return () => window.removeEventListener('keydown', command)
  }, [mini.mini])
  function openKeyboardHelp() {
    setSettingsOpen(false)
    requestAnimationFrame(() => setKeyboardOpen(true))
  }

  const hour = new Date().getHours()
  const greeting = hour < 5 ? t('夜深了', 'Late night') : hour < 11 ? t('早上好', 'Good morning') : hour < 14 ? t('中午好', 'Good afternoon') : hour < 18 ? t('下午好', 'Good afternoon') : t('晚上好', 'Good evening')
  const pageTitle: Record<string, string> = { '首页': t('首页', 'Home'), '搜索': t('搜索', 'Search'), '曲库': t('曲库', 'Library'), '账号': t('账号', 'Accounts'), '歌词': t('歌词', 'Lyrics') }
  const navLabel = (text: string) => english ? ({ '首页': 'Home', '搜索': 'Search', '曲库': 'Library', '账号': 'Accounts' }[text] || text) : text
  const collection = (filter: string) => active === '曲库' && libraryFilter === filter

  return (
    <main ref={setShell} lang={english ? 'en' : 'zh-CN'} className={`app-shell${immersive ? ' immersive-player' : ''}${mini.mini ? ' mini-player' : ''}`} data-theme="light" data-view={active} style={{ '--current-artwork': `url("${artwork}")` } as CSSProperties}>
      <div className="artwork-atmosphere" aria-hidden="true" />
      <aside className="sidebar">
        <GlassSurface solid={solid} finish="regular" lens="panel" className="sidebar-panel">
          <div className="brand" data-tauri-drag-region><span className="brand-mark"><Waves size={15} strokeWidth={2.2} /></span><span data-tauri-drag-region>melo</span></div>
          <nav className="nav-list" aria-label={t("主导航")}>
            {[[Home, '首页'], [Search, '搜索'], [Library, '曲库'], [Settings, '账号']].map(([Icon, label]) => {
              const I = Icon as typeof Home; const text = label as string
              return <GlassNavItem key={text} solid={solid} selected={active === text && !(text === '曲库' && libraryFilter)} onClick={() => { if (text === '曲库') setLibraryFilter(null); setActive(text) }}><I size={17} />{navLabel(text)}{text === '搜索' && <kbd className="nav-shortcut" aria-hidden="true">{/Mac/i.test(navigator.platform) ? '⌘K' : 'Ctrl K'}</kbd>}</GlassNavItem>
            })}
          </nav>
          <div className="side-label">{t("你的音乐")}<button aria-label={t("新建歌单")} title={t('导入歌单')} onClick={() => { setLibraryFilter(null); setActive('曲库') }}><Plus size={14} /></button></div>
          <nav className="nav-list" aria-label={t('你的音乐')}>
            <GlassNavItem solid={solid} selected={collection('loved')} onClick={() => { setLibraryFilter('loved'); setActive('曲库') }}><Heart size={17} />{t("我喜欢的音乐")}</GlassNavItem>
            <GlassNavItem solid={solid} selected={collection('recent')} onClick={() => { setLibraryFilter('recent'); setActive('曲库') }}><ListMusic size={17} />{t("最近播放")}</GlassNavItem>
            <GlassNavItem solid={solid} selected={false} onClick={() => { setLibraryFilter(null); setActive('曲库') }}><Disc3 size={17} />{t("专辑收藏")}</GlassNavItem>
          </nav>
          <button className="sidebar-bottom" onClick={() => setSettingsOpen(true)} aria-label={t('设置', 'Settings')} title={`${t('设置', 'Settings')}  ${/Mac/i.test(navigator.platform) ? '⌘,' : 'Ctrl+,'}`}><span className="avatar"><UserRound size={15} /></span><span className="sidebar-bottom-copy"><strong>{t("本地音乐")}</strong><small>{t("你的音乐，只属于你")}</small></span><MoreHorizontal size={16} /></button>
        </GlassSurface>
      </aside>

      <section className="main-view">
        <header className="topbar" data-tauri-drag-region>
          {!mini.mini && !immersive && <GlassSurface solid={solid} finish="regular" lens="control" className="topbar-surface" aria-hidden="true" data-tauri-drag-region />}
          {mini.mini ? <span className="mini-brand" data-tauri-drag-region>melo<span data-tauri-drag-region>{t('迷你播放器')}</span></span>
            : immersive ? <div className="immersive-heading"><button ref={collapseButton} className="icon-button collapse-player" aria-label={t('收起正在播放')} onClick={closeNowPlaying}><ChevronDown size={18} /></button><span data-tauri-drag-region>{t('正在播放')}</span></div>
            : <div className="page-title" data-tauri-drag-region><span data-tauri-drag-region>{pageTitle[active] || active}</span></div>}
          <div className="top-actions">{mini.mini && <div className="toolbar-group">
            <button className="icon-button" aria-label={t('窗口置顶')} aria-pressed={mini.pinned} title={t('窗口置顶')} disabled={mini.busy || !isDesktop()} onClick={() => void mini.change(mini.pinned ? 'unpin' : 'pin')}><Pin size={15} fill={mini.pinned ? 'currentColor' : 'none'} /></button>
            <button ref={miniReturn} className="icon-button" aria-label={t('返回完整窗口')} title={t('返回完整窗口')} disabled={mini.busy} onClick={() => void exitMini()}><Maximize2 size={15} /></button>
          </div>}<WindowControls solid={solid} compact={mini.mini} /></div>
        </header>
        <div className="content-scroll" ref={contentScroll} hidden={mini.mini} inert={mini.mini} onScroll={event => { const scrolled = event.currentTarget.scrollTop > 48; if (shell && shell.hasAttribute('data-scrolled') !== scrolled) shell.toggleAttribute('data-scrolled', scrolled) }}>
          <div className="page" key={active === '歌词' || immersive ? 'lyrics' : active + (libraryFilter || '')}>
          {active === '首页' && <><section className="greeting"><div className="eyebrow">{greeting}</div><h1>{t('让音乐，', 'Let music ')}<em>{t('慢下来。', 'slow you down.')}</em></h1><p>{t('把此刻的心情，交给下一首歌。', 'Let the next song meet you where you are.')}</p></section>
          <SpeedDial solid={solid} onPreview={i => void player.select({ ...demoTracks[i], key: String(i), durationMs: [237000, 234000, 316000, 294000][i] })} english={english} onOpen={id => { setLibraryFilter(id); setActive('曲库') }} />
          </>}
          {active === '首页' && <Recommendations solid={solid} currentKey={current.key} onPlay={(track, queue) => { setTracks(queue); void player.select(track) }} onLike={async track => { if (!track.libraryId) return; await loveTrack(track.libraryId, !track.loved); if (track.key === currentRef.current.key) setLiked(!track.loved); setLibraryRevision(value => value + 1) }} onBan={removeBanned} previewTracks={tracks} />}
          {(active === '歌词' || immersive) && <LyricsPage track={current} artwork={artwork} clock={player.clock} onSeek={player.seek} reducedMotion={reducedEffects} />}
          {active === '账号' && <AccountsPage solid={solid} />}
          {active === '曲库' && <LibraryPage key={libraryFilter || 'all'} suspended={mini.mini} initialPlaylist={libraryFilter} revision={libraryRevision} onLove={(track, value) => { if (track.key === currentRef.current.key) { likeOperation.current++; setLiked(value) } }} solid={solid} currentKey={current.key} onSelect={track => void player.select(track)} onQueue={editQueue} previewTracks={tracks} />}
          {active === '搜索' && <SearchPage search={musicSearch} input={searchInput} />}
          {active === '搜索' && <section className="section-block track-section">
            <div className="section-heading"><div><span className="kicker">{t("从熟悉开始")}</span><h2>{t(active === '搜索' ? '搜索结果' : '为你留住的旋律')}</h2></div><GlassAction solid={solid} disabled={!isDesktop()} onClick={() => void importLocal()} icon={<FolderOpen />}>{t("导入本地音乐")}</GlassAction></div>
            <TrackList tracks={musicSearch.results} currentKey={current.key} liked={liked} onLike={() => setLiked(!liked)} onSelect={track => { if (active === '搜索') setTracks(previous => previous.some(item => item.key === track.key) ? previous : [...previous, track]); void player.select(track) }} />
          </section>}
          {localError && <p role="alert" className="playback-error">{localError}</p>}
          {!immersive && active !== '歌词' && <footer className="footer-note">{t("音乐库还在生长。")}<span>{t("导入你的音乐，开启专属旅程。")}</span></footer>}
          </div>
        </div>
      </section>

      <div className="player-wrap"><GlassSurface solid={solid} finish="regular" lens="capsule" className="player-bar">
        <div className="now-playing"><button ref={expandButton} className={`cover now-cover expand-player ${current.art}`} aria-label={t(mini.mini ? "返回完整窗口" : immersive ? "收起封面" : "展开正在播放")} aria-expanded={immersive && !mini.mini} onClick={mini.mini ? () => void exitMini() : immersive ? closeNowPlaying : openNowPlaying}><ChevronUp size={18} aria-hidden="true" /></button><div className="now-copy"><strong>{current.title}</strong><small>{player.loading ? t('正在准备音乐…') : player.restored ? t('已恢复，点击播放继续') : current.artist}</small></div><button className={`like-button ${liked ? 'liked' : ''}`} aria-label={t("喜欢当前歌曲")} aria-pressed={liked} onClick={() => void likeCurrent()}><Heart size={16} fill={liked ? 'currentColor' : 'none'} /></button></div>
        <div className="player-center"><div className="transport"><button className="transport-skip" aria-label={t("上一首")} onClick={() => skip(-1)}><SkipBack size={18} fill="currentColor" /></button><GlassPlayButton solid={solid} loading={player.loading} disabled={isDesktop() && !player.current} label={t(playing ? '暂停' : '播放')} onClick={player.toggle}>{playing ? <Pause fill="currentColor" /> : <Play fill="currentColor" className="play-glyph" />}</GlassPlayButton><button className="transport-skip" aria-label={t("下一首")} onClick={() => skip(1)}><SkipForward size={18} fill="currentColor" /></button></div><PlaybackTimeline clock={player.clock} onSeek={player.seek} disabled={player.loading || (isDesktop() && !player.current)} /></div>
        <div className="player-right"><button className="icon-button" aria-label={t("歌词")} aria-pressed={active === '歌词'} title={t('歌词')} onClick={() => fullWindowAction(() => setActive(active === '歌词' ? '首页' : '歌词'))}><Mic2 size={16} /></button><button className="icon-button queue-button" data-playback-mode={playbackMode} aria-label={t("播放队列")} title={t('播放队列')} onClick={() => fullWindowAction(() => setQueueOpen(true))}><ListMusic size={16} /></button><button className={`icon-button ${player.sleepTimer?.remainingMs != null ? 'sleep-timer-active' : ''}`} aria-label={t("音频设置")} title={t('音频设置')} onClick={() => fullWindowAction(() => setAudioOpen(true))}><SlidersHorizontal size={16} /></button><VolumeControls volume={volume} solid={solid} />{!mini.mini && <button ref={miniEntry} className="icon-button mini-entry" aria-label={t('迷你播放器')} title={t('迷你播放器')} disabled={mini.busy} onClick={() => void mini.change('enter')}><PictureInPicture2 size={16} /></button>}</div>
      </GlassSurface></div>
      {player.error && <div role="alert" className="player-error"><span>{t("播放失败：")}{player.error}</span><button onClick={player.retrySelection}>{t("重试")}</button></div>}
      {mini.error && <div role="alert" className="mini-window-error">{t("窗口操作失败，请重试")}<small>{mini.error}</small><button onClick={() => void exitMini()}>{t("返回完整窗口")}</button></div>}
      {!mini.mini && <UpdateNotice solid={solid} updates={updates} />}
      <KeyboardHelp solid={solid} open={keyboardOpen} onOpenChange={setKeyboardOpen} enabled={keyboard.enabled} onEnabledChange={keyboard.change} />
      <AudioSettings solid={solid} open={audioOpen} onOpenChange={setAudioOpen} volume={volume} sleepTimer={player.sleepTimer} />
      <GlassModal solid={solid} open={queueOpen} onOpenChange={setQueueOpen} title={t("接下来播放")}>
        <p className="modal-intro">{t("让喜欢的旋律，陪你多停留一会儿。")}</p>
        <PlaybackModePicker value={playbackMode} onChange={changePlaybackMode} />
        <label className="playback-memory-setting"><input type="checkbox" checked={memory.enabled} onChange={event => memory.change(event.target.checked)} /><span>{t('记住播放进度与队列')}<small>{t('重开后暂停等你，点击播放接着听。')}</small></span></label>
        {queueOpen && <QueueEditor tracks={tracks} currentKey={current.key} onChange={editQueue} onSelect={track => { if (track.key !== player.current?.key) void player.select(track); setQueueOpen(false) }} />}
      </GlassModal>
      <GlassModal solid={solid} open={settingsOpen} onOpenChange={setSettingsOpen} title={t('设置', 'Settings')}>
        <section className="settings-group" aria-label={t('外观', 'Appearance')}>
          <h3>{t('外观', 'Appearance')}</h3>
          <div className="setting-row"><span>{t('材质')}<small>{t(reducedEffects ? '已跟随系统“减少动态效果”，使用纯色。' : '液态玻璃只用在播放条、侧栏和滚动后的顶栏。', reducedEffects ? 'Following the system Reduce Motion setting: solid.' : 'Glass is used only for the player, sidebar and scrolled toolbar.')}</small></span><div className="segmented" role="group" aria-label={t('材质')}>
            <button aria-pressed={!solid} disabled={reducedEffects} onClick={() => { if (solid) toggleAppearance() }}>{t('液态玻璃', 'Liquid Glass')}</button>
            <button aria-pressed={solid} disabled={reducedEffects} aria-label={t('纯色模式')} onClick={() => { if (!solid) toggleAppearance() }}>{t('纯色', 'Solid')}</button>
          </div></div>
          <div className="setting-row"><span>{t('语言', 'Language')}</span><div className="segmented" role="group" aria-label="Language / 语言">
            <button aria-pressed={!english} lang="zh-CN" onClick={() => { if (english) toggleLanguage() }}>中文</button>
            <button aria-pressed={english} lang="en" onClick={() => { if (!english) toggleLanguage() }}>English</button>
          </div></div>
        </section>
        <section className="settings-group" aria-label={t('键盘快捷键')}>
          <h3>{t('键盘快捷键')}</h3>
          <div className="setting-row"><label className="keyboard-preference"><input type="checkbox" checked={keyboard.enabled} onChange={event => keyboard.change(event.target.checked)} />{t('启用播放器快捷键')}</label><button className="text-button" onClick={openKeyboardHelp}>{t('查看全部', 'Show all')}<kbd>{/Mac/i.test(navigator.platform) ? '⌘/' : 'Ctrl /'}</kbd></button></div>
        </section>
        <UpdateSettings solid={solid} updates={updates} />
        <div className="material-options"><GlassAction solid={solid} className="primary-action" onClick={() => setSettingsOpen(false)}>{t('完成', 'Done')}</GlassAction></div>
      </GlassModal>
    </main>
  )
}
