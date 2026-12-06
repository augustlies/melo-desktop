import { useState } from 'react'
import {
  AudioLines, Disc3, Heart, Home, Library, ListMusic, MoreHorizontal,
  Pause, Play, Plus, Search, SkipBack, SkipForward, SlidersHorizontal,
  Volume2, Waves, Sparkles,
} from 'lucide-react'
import './App.css'
import { GlassPlayButton } from './components/glass/GlassPlayButton'
import { WindowControls } from './components/WindowControls'
import { useAppearance } from './lib/useAppearance'

const pinned = [
  { title: '晚风收藏', subtitle: '歌单 · 32 首', art: 'art-sunset' },
  { title: 'Midnight City', subtitle: '专辑 · M83', art: 'art-city' },
  { title: '慢慢喜欢你', subtitle: '歌曲 · 莫文蔚', art: 'art-flower' },
  { title: 'Afterglow', subtitle: '歌单 · 18 首', art: 'art-ocean' },
]
const tracks = [
  { title: 'Sunset Lover', artist: 'Petit Biscuit', album: 'Presence', time: '3:57', art: 'art-sunset' },
  { title: 'Sweet Disposition', artist: 'The Temper Trap', album: 'Conditions', time: '3:54', art: 'art-city' },
  { title: 'A Walk', artist: 'Tycho', album: 'Dive', time: '5:16', art: 'art-ocean' },
  { title: 'Plastic Love', artist: 'Mariya Takeuchi', album: 'Variety', time: '4:54', art: 'art-flower' },
]

export default function App() {
  const [playing, setPlaying] = useState(true)
  const [active, setActive] = useState('首页')
  const [liked, setLiked] = useState(false)
  const { solid, reducedEffects, toggleAppearance } = useAppearance()

  return (
    <main className="app-shell" data-theme="dark">
      <div className="ambient ambient-one" /><div className="ambient ambient-two" />
      <aside className="sidebar">
        <div className="brand"><span className="brand-mark"><Waves size={19} /></span><span>melo</span></div>
        <div className="side-label">发现</div>
        <nav className="nav-list" aria-label="主导航">
          {[[Home, '首页'], [Search, '搜索'], [Library, '曲库']].map(([Icon, label]) => {
            const I = Icon as typeof Home; const text = label as string
            return <button key={text} className={`nav-item ${active === text ? 'selected' : ''}`} onClick={() => setActive(text)}><I size={18} />{text}</button>
          })}
        </nav>
        <div className="side-label collection-label">你的音乐 <button aria-label="新建歌单"><Plus size={15} /></button></div>
        <nav className="nav-list">
          <button className="nav-item"><Heart size={18} />我喜欢的音乐</button>
          <button className="nav-item"><ListMusic size={18} />最近播放</button>
          <button className="nav-item"><Disc3 size={18} />专辑收藏</button>
        </nav>
        <div className="sidebar-bottom"><div className="avatar">M</div><div><strong>本地音乐</strong><small>你的音乐，只属于你</small></div><MoreHorizontal size={18} /></div>
      </aside>

      <section className="main-view">
        <header className="topbar" data-tauri-drag-region>
          <div className="breadcrumbs" data-tauri-drag-region><span data-tauri-drag-region>你的音乐空间</span><span className="crumb-dot" data-tauri-drag-region>·</span><span data-tauri-drag-region>为你精选</span></div>
          <div className="top-actions"><button className="appearance-toggle" aria-label="纯色模式" aria-pressed={solid} disabled={reducedEffects} title={reducedEffects ? '已跟随系统减少动态效果设置' : '切换液态玻璃 / 纯色'} onClick={toggleAppearance}><Sparkles size={15} /><span>{solid ? '纯色' : '液态玻璃'}</span></button><WindowControls /></div>
        </header>
        <div className="content-scroll">
          <section className="greeting"><div className="eyebrow"><span className="eyebrow-line" /> YOUR SOUND, YOUR SPACE</div><h1>让音乐，<em>慢下来。</em></h1><p>把此刻的心情，交给下一首歌。</p></section>
          <section className="section-block speed-section">
            <div className="section-heading"><div><span className="kicker">一键抵达</span><h2>常听常新</h2></div><button className="text-button">编辑磁贴 <SlidersHorizontal size={14} /></button></div>
            <div className="speed-dial">{pinned.map((item, i) => <button className="dial-card" key={item.title}>
              <span className={`cover dial-cover ${item.art}`}><span className="cover-index">0{i + 1}</span><span className="cover-play"><Play size={16} fill="currentColor" /></span></span><span className="dial-copy"><strong>{item.title}</strong><small>{item.subtitle}</small></span>
            </button>)}</div>
          </section>
          <section className="section-block track-section">
            <div className="section-heading"><div><span className="kicker">从熟悉开始</span><h2>为你留住的旋律</h2></div><button className="text-button">全部播放 <Play size={13} fill="currentColor" /></button></div>
            <div className="track-list">{tracks.map((track, i) => <div className={`track-row ${i === 0 ? 'current' : ''}`} key={track.title} role="group" aria-label={`${track.title} - ${track.artist}`} tabIndex={0} onClick={() => setPlaying(true)} onKeyDown={e => { if (e.key === 'Enter' || e.key === ' ') setPlaying(true) }}>
              <span className={`cover track-cover ${track.art}`}>{i === 0 && <AudioLines size={15} />}</span><span className="track-title"><strong>{track.title}</strong><small>{track.artist}</small></span><span className="track-album">{track.album}</span><button className={`like-button ${i === 0 && liked ? 'liked' : ''}`} aria-label="喜欢" onClick={e => { e.stopPropagation(); setLiked(!liked) }}><Heart size={16} fill={i === 0 && liked ? 'currentColor' : 'none'} /></button><span className="track-time">{track.time}</span>
            </div>)}</div>
          </section>
          <footer className="footer-note">音乐库还在生长。<span>导入你的音乐，开启专属旅程。</span></footer>
        </div>
      </section>

      <div className="player-wrap"><div className="player-bar">
        <div className="now-playing"><span className="cover now-cover art-sunset" /><div className="now-copy"><strong>Sunset Lover</strong><small>Petit Biscuit</small></div><button className={`like-button ${liked ? 'liked' : ''}`} aria-label="喜欢当前歌曲" onClick={() => setLiked(!liked)}><Heart size={16} fill={liked ? 'currentColor' : 'none'} /></button></div>
        <div className="player-center"><div className="transport"><button aria-label="上一首"><SkipBack size={16} fill="currentColor" /></button><GlassPlayButton solid={solid} label={playing ? '暂停' : '播放'} onClick={() => setPlaying(!playing)}>{playing ? <Pause fill="currentColor" /> : <Play fill="currentColor" />}</GlassPlayButton><button aria-label="下一首"><SkipForward size={16} fill="currentColor" /></button></div><div className="timeline"><span>1:24</span><div className="progress"><i /></div><span>3:57</span></div></div>
        <div className="player-right"><button className="icon-button queue-button" aria-label="播放队列"><ListMusic size={17} /></button><Volume2 size={17} /><div className="volume"><i /></div></div>
      </div></div>
    </main>
  )
}
