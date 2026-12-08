import { useLanguage } from '../lib/useLanguage'
import { useEffect, useRef, useState } from 'react'
import { Check, Link2, LogOut, RefreshCw } from 'lucide-react'
import { GlassAction } from '../components/glass/GlassSurface'
import { beginYtmLogin, cancelAccount, cancelSelfhost, getCredentialStatus, isDesktop, loginSpotify, onAccountLogin, removeCredential, storeCredential, syncSpotify, type CredentialId } from '../lib/ipc'
import './AccountsPage.css'
import { SelfHostedSources } from '../components/SelfHostedSources'

export function AccountsPage({ solid }: { solid: boolean }) {
  const { t } = useLanguage()
  const [configured, setConfigured] = useState<CredentialId[]>([])
  const [busy, setBusy] = useState<string | null>('status')
  const [cancelling, setCancelling] = useState(false)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const [clientId, setClientId] = useState('')
  const [port, setPort] = useState('43821')
  const lbRef = useRef<HTMLInputElement>(null)
  const lastfmRef = useRef<HTMLInputElement>(null)
  const cookieRef = useRef<HTMLTextAreaElement>(null)
  const sequence = useRef(0)
  const pendingYtm = useRef<number | null>(null)
  const running = useRef<string | null>(null)
  const selfhostRequest = useRef<number | null>(null)
  const desktop = isDesktop()

  useEffect(() => {
    let disposed = false
    let unlisten: (() => void) | null = null
    const operation = ++sequence.current
    void (async () => {
      try {
        unlisten = await onAccountLogin(event => {
          if (disposed || event.requestId !== pendingYtm.current) return
          pendingYtm.current = null
          running.current = null
          setBusy(null)
          if (event.error) { setMessage(''); setError(event.error); return }
          setConfigured(previous => [...previous.filter(id => id !== 'ytm_cookie'), 'ytm_cookie'])
          setMessage('YouTube Music Cookie 已加密保存。可以回到搜索尝试播放。')
        })
        if (disposed) { unlisten?.(); return }
        const result = await getCredentialStatus()
        if (!disposed && operation === sequence.current) setConfigured(result?.configured ?? [])
      } catch (cause) { if (!disposed) setError(String(cause)) }
      finally { if (!disposed && operation === sequence.current) setBusy(null) }
    })()
    return () => {
      disposed = true; sequence.current++; unlisten?.()
      if (running.current === 'ytm' || running.current === 'spotify' || running.current === 'sync') {
        void cancelAccount(running.current === 'ytm' ? 'ytm' : 'spotify').catch(() => {})
      }
      if (selfhostRequest.current !== null) {
        void cancelSelfhost(selfhostRequest.current).catch(() => {})
      }
      pendingYtm.current = null
    }
  }, [])

  async function run(name: string, action: () => Promise<string>) {
    if (running.current) return
    const operation = ++sequence.current
    selfhostRequest.current = null
    setCancelling(false)
    setBusy(name); running.current = name; setError(''); setMessage('')
    try {
      const message = await action()
      if (operation !== sequence.current) return
      setMessage(message)
      const status = await getCredentialStatus()
      if (operation === sequence.current) setConfigured(status?.configured ?? [])
    } catch (cause) { if (operation === sequence.current) setError(String(cause)) }
    finally { if (operation === sequence.current) { setBusy(null); running.current = null; selfhostRequest.current = null } }
  }
  async function cancelSelfhostOperation() {
    if (cancelling || selfhostRequest.current === null) return
    const operation = sequence.current
    setCancelling(true)
    try { await cancelSelfhost(selfhostRequest.current) }
    catch (cause) {
      if (operation === sequence.current && running.current) { setError(String(cause)); setCancelling(false) }
    }
  }
  async function startYtm() {
    setBusy('ytm'); running.current = 'ytm'; setError(''); setMessage('请在独立窗口登录。完成后窗口会自动关闭。')
    const login = beginYtmLogin()
    pendingYtm.current = login.requestId
    try { await login.result }
    catch (cause) {
      if (pendingYtm.current !== login.requestId) return
      pendingYtm.current = null; running.current = null; setBusy(null); setError(String(cause))
    }
  }
  const disabled = !desktop || busy !== null
  const validClient = /^[a-fA-F0-9]{32}$/.test(clientId.trim())
  const validPort = /^\d+$/.test(port) && Number(port) >= 1024 && Number(port) <= 65535

  return <section className="accounts-page">
    <span className="kicker">{t("把喜欢的音乐，带回这里")}</span><h1>{t("音乐账号")}</h1>
    <p className="accounts-intro">{t("连接你的收藏，让旋律继续。凭据保存在这台设备的加密仓库中。")}</p>
    {!desktop && <p className="account-notice">{t("请在桌面应用中连接账号；浏览器预览不会保存凭据。")}</p>}
    {error && <p role="alert" className="account-notice account-error">{error}</p>}
    {message && <p role="status" className="account-notice">{t(message)}</p>}
    <article className="account-card">
      <div className="account-heading"><span className="provider-mark youtube-mark">▶</span><div><h2>YouTube Music</h2><p>{configured.includes('ytm_cookie') ? t('Cookie 已保存 · 登录状态取决于平台会话有效期') : t('登录后，尝试访问需要账号的音乐')}</p></div>{configured.includes('ytm_cookie') && <Check aria-label={t("YouTube Music 已连接")} size={20} />}</div>
      <div className="account-actions"><GlassAction solid={solid} disabled={disabled} onClick={() => void startYtm()} icon={<Link2 />}>{t("打开登录窗口")}</GlassAction><GlassAction solid={solid} disabled={disabled || !configured.includes('ytm_cookie')} onClick={() => void run('remove', async () => { await removeCredential('ytm_cookie'); return t('YouTube Music 凭据已移除。') })} icon={<LogOut />}>{t("移除 Cookie")}</GlassAction></div>
      <details><summary>{t("无法在窗口登录？手动粘贴 Cookie")}</summary><p>{t("在自己的浏览器中登录 music.youtube.com，从开发者工具的请求头复制 Cookie，或使用 Netscape Cookie 文件内容。")}</p>
        <form onSubmit={event => {
          event.preventDefault()
          const cookie = cookieRef.current?.value ?? ''
          if (cookieRef.current) cookieRef.current.value = ''
          void run('cookie', async () => { await storeCredential('ytm_cookie', cookie); return t('Cookie 已加密保存。') })
        }}><label htmlFor="ytm-cookie">YouTube Music Cookie</label><textarea ref={cookieRef} id="ytm-cookie" name="ytm-cookie" rows={3} autoComplete="off" spellCheck={false} placeholder={t("粘贴后保存，输入框将立即清空")} disabled={disabled} /><GlassAction solid={solid} disabled={disabled} type="submit">{t("加密保存 Cookie")}</GlassAction></form>
      </details>
    </article>
    <article className="account-card">
      <div className="account-heading"><span className="provider-mark spotify-mark">≋</span><div><h2>Spotify</h2><p>{configured.includes('spotify_tokens') ? t('已授权 · 支持同步喜欢的音乐和本人歌单') : t('使用你自己的开发者应用连接收藏')}</p></div>{configured.includes('spotify_tokens') && <Check aria-label={t("Spotify 已连接")} size={20} />}</div>
      <form onSubmit={event => { event.preventDefault(); void run('spotify', async () => { await loginSpotify(clientId.trim(), Number(port)); return t('Spotify 授权已保存，可以同步收藏了。') }) }}>
        <label htmlFor="spotify-client">Client ID</label><input id="spotify-client" autoComplete="off" value={clientId} onChange={event => setClientId(event.target.value)} placeholder={t("Spotify Developer Dashboard 中的 Client ID")} disabled={disabled} />
        <label htmlFor="spotify-port">{t("本地回调端口")}</label><input id="spotify-port" inputMode="numeric" value={port} onChange={event => setPort(event.target.value)} disabled={disabled} />
        <p className="redirect-note">{t("在开发者面板登记 Redirect URI：")}<code>http://127.0.0.1:{validPort ? port : t('端口')}/callback</code>{t("。使用 PKCE，无需 Client Secret；开发模式需将账号加入白名单。")}</p>
        <div className="account-actions"><GlassAction solid={solid} type="submit" disabled={disabled || !validClient || !validPort} icon={<Link2 />}>{t("在浏览器授权")}</GlassAction><GlassAction solid={solid} disabled={disabled || !configured.includes('spotify_tokens')} type="button" onClick={() => void run('sync', async () => { const result = await syncSpotify(); return t(`已同步 ${result.summary.playlists} 个歌单、${result.summary.tracks} 个歌单曲目。元数据已保存，播放源匹配将在后续提供。`, `Synced ${result.summary.playlists} playlists and ${result.summary.tracks} playlist tracks. Metadata saved; playback sources match when played.`) })} icon={<RefreshCw />}>{t("同步收藏与本人歌单")}</GlassAction><GlassAction solid={solid} disabled={disabled || !configured.includes('spotify_tokens')} type="button" onClick={() => void run('remove', async () => { await removeCredential('spotify_tokens'); return t('Spotify 凭据已移除，已同步的音乐元数据保留。') })} icon={<LogOut />}>{t("退出账号")}</GlassAction></div>
      </form>
    </article>
    {(busy === 'ytm' || busy === 'spotify' || busy === 'sync') && <div className="account-pending" role="status"><span>{busy === 'sync' ? t('正在同步，请稍候…') : t('等待登录，最长 5 分钟…')}</span><GlassAction solid={solid} onClick={() => { setMessage(t('正在取消，请稍候…')); void cancelAccount(busy === 'ytm' ? 'ytm' : 'spotify').catch(cause => setError(String(cause))) }}>{t("取消操作")}</GlassAction></div>}
    {([['listenbrainz_token', 'ListenBrainz', t('免费 User Token'), lbRef], ['lastfm_key', 'Last.fm', t('可选 Pro API Key'), lastfmRef]] as const).map(([id, name, label, ref]) => <article className="account-card" key={id}>
      <div className="account-heading"><span className="provider-mark">♫</span><div><h2>{name}</h2><p>{configured.includes(id) ? t('凭据已加密保存') : id === 'listenbrainz_token' ? t('免费账号的 User Token，用于发现新歌与 MusicBrainz 身份查找') : t('可选 BYOK 增强，仅提升已有曲库候选的关联度')}</p></div>{configured.includes(id) && <Check aria-label={t(`${name} 已连接`, `${name} connected`)} size={20} />}</div>
      <form onSubmit={event => { event.preventDefault(); const value = ref.current?.value || ''; if (ref.current) ref.current.value = ''; void run(id, async () => { await storeCredential(id, value); return t(`${name} 凭据已加密保存。`, `${name} credentials encrypted and saved.`) }) }}>
        <label htmlFor={id}>{name} {t(label)}</label><input id={id} type="password" ref={ref} autoComplete="off" spellCheck={false} disabled={disabled} placeholder={t("保存后立即清空")} />
        {id === 'listenbrainz_token' && <p className="redirect-note">{t("在 listenbrainz.org 登录后，于 Settings → User token 获取。首页勾选联网发现后才会请求远端；播放历史留在本地。")}</p>}
        <div className="account-actions"><GlassAction solid={solid} type="submit" disabled={disabled}>{t("加密保存")} {name}</GlassAction><GlassAction solid={solid} type="button" disabled={disabled || !configured.includes(id)} onClick={() => void run('remove', async () => { await removeCredential(id); return t(`${name} 凭据已移除。`, `${name} credentials removed.`) })} icon={<LogOut />}>{t("移除")} {name}</GlassAction></div>
      </form>
    </article>)}
    <SelfHostedSources registerRequest={id => { selfhostRequest.current = id }} busy={busy} cancelling={cancelling} cancel={() => void cancelSelfhostOperation()} solid={solid} configured={configured} disabled={disabled} run={run} />
  </section>
}
