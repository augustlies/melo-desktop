import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, ArrowRight, Pin, Play, X } from 'lucide-react'
import * as ipc from '../lib/ipc'
import { GlassSurface } from './glass/GlassSurface'

export function SpeedDial({ onOpen, onPreview, solid, english = false }: { onOpen: (id: string) => void; onPreview: (index: number) => void; solid: boolean; english?: boolean }) {
  const [lists, setLists] = useState<ipc.LibraryPlaylist[]>([])
  const [editing, setEditing] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const mounted = useRef(false)
  const sequence = useRef(0)
  useEffect(() => {
    mounted.current = true
    const operation = ++sequence.current
    if (ipc.isDesktop()) void ipc.readPlaylists().then(response => { if (mounted.current && operation === sequence.current) setLists(response.data || []) }).catch(cause => { if (mounted.current && operation === sequence.current) setError(String(cause)) })
    return () => { mounted.current = false; sequence.current++ }
  }, [])
  const pinned = lists.filter(list => list.pinned)
  const preview = !ipc.isDesktop()
  async function save(ids: string[]) {
    if (busy) return
    const operation = ++sequence.current; setBusy(true); setError('')
    try {
      await ipc.setPinnedPlaylists(ids)
      if (!mounted.current || operation !== sequence.current) return
      setLists(previous => [...ids.map(id => ({ ...previous.find(list => list.id === id)!, pinned: true })), ...previous.filter(list => !ids.includes(list.id)).map(list => ({ ...list, pinned: false }))])
    } catch (cause) { if (mounted.current && operation === sequence.current) setError(String(cause)) }
    finally { if (mounted.current && operation === sequence.current) setBusy(false) }
  }
  function move(index: number, offset: number) {
    const ids = pinned.map(list => list.id)
    ;[ids[index], ids[index + offset]] = [ids[index + offset], ids[index]]
    void save(ids)
  }
  return <section className="section-block speed-section">
    <div className="section-heading"><div><span className="kicker">SPEED DIAL</span><h2>{english ? 'Always within reach' : '常听常新'}</h2></div><button className="text-button" aria-expanded={editing} onClick={() => setEditing(value => !value)}><Pin size={14} />{english ? 'Manage pins' : '管理固定'}</button></div>
    <div className="speed-dial">{preview && ['晚风收藏', 'Midnight City', '慢慢喜欢你', 'Afterglow'].map((name, index) => <button className="dial-card" key={name} onClick={() => onPreview(index)}><span className={`cover dial-cover ${['art-sunset', 'art-city', 'art-flower', 'art-ocean'][index]}`}><span className="cover-index">0{index + 1}</span><GlassSurface solid={solid} className="cover-play" aria-hidden="true"><Play size={16} fill="currentColor" /></GlassSurface></span><span className="dial-copy"><strong>{name}</strong><small>{english ? 'Preview playlist' : '预览歌单'}</small></span></button>)}{pinned.map((list, index) => <div className="dial-card" key={list.id}>
      <button className="dial-open" onClick={() => onOpen(list.id)}><span className={`cover dial-cover ${['art-sunset', 'art-city', 'art-flower', 'art-ocean'][index % 4]}`}><span className="cover-index">0{index + 1}</span><Pin size={22} /></span><span className="dial-copy"><strong>{list.name}</strong><small>{list.count} {english ? 'tracks' : '首'}</small></span></button>
      {editing && <div className="dial-actions"><button aria-label={`${english ? 'Move left' : '左移'} ${list.name}`} disabled={busy || index === 0} onClick={() => move(index, -1)}><ArrowLeft size={14} /></button><button aria-label={`${english ? 'Move right' : '右移'} ${list.name}`} disabled={busy || index === pinned.length - 1} onClick={() => move(index, 1)}><ArrowRight size={14} /></button><button aria-label={`${english ? 'Unpin' : '取消固定'} ${list.name}`} disabled={busy} onClick={() => void save(pinned.filter(item => item.id !== list.id).map(item => item.id))}><X size={14} /></button></div>}
    </div>)}</div>
    {!pinned.length && !preview && <p className="empty-note">{english ? 'Pin an imported playlist to make it yours.' : '固定导入的歌单，让喜欢的旋律一键抵达。'}</p>}
    {editing && <div className="pin-picker">{lists.filter(list => !list.pinned).map(list => <button key={list.id} disabled={busy || pinned.length >= 8} onClick={() => void save([...pinned.map(item => item.id), list.id])}><Pin size={13} />{list.name}</button>)}{!lists.length && <p>{english ? 'Import playlists from Library first.' : '先到曲库导入歌单，再在这里固定。'}</p>}<small>{pinned.length} / 8</small></div>}
    {error && <p role="alert" className="playback-error">{error}</p>}
  </section>
}
