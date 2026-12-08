import { useRef } from 'react'
import { Check, LogOut, Radio, RefreshCw } from 'lucide-react'
import { GlassAction } from './glass/GlassSurface'
import { configureSelfhost, checkSelfhost, importSelfhost, removeCredential, type CredentialId, type SelfhostKind } from '../lib/ipc'
import { useLanguage } from '../lib/useLanguage'

type Props = { registerRequest: (id: number) => void; busy: string | null; cancelling: boolean; cancel: () => void; configured: CredentialId[]; disabled: boolean; solid: boolean; run: (name: string, action: () => Promise<string>) => Promise<void> }
export function SelfHostedSources(props: Props) {
  return <>{(['opensubsonic', 'http'] as const).map(kind => <Connection key={kind} kind={kind} {...props} />)}</>
}
function Connection({ kind, registerRequest, busy, cancelling, cancel, configured, disabled, solid, run }: Props & { kind: SelfhostKind }) {
  const { t } = useLanguage()
  const form = useRef<HTMLFormElement>(null)
  const query = useRef<HTMLInputElement>(null)
  const id = kind === 'opensubsonic' ? 'subsonic_config' : 'http_source_config'
  const connected = configured.includes(id)
  const name = kind === 'opensubsonic' ? 'OpenSubsonic / Navidrome' : t('HTTP 自建音源')
  const prefix = `source-${kind}`
  const cancellation = <div className="account-pending" role="status"><span>{t('正在访问自建音源，请稍候…')}</span><GlassAction solid={solid} type="button" disabled={cancelling} onClick={cancel}>{t(cancelling ? '正在取消，请稍候…' : '取消操作')}</GlassAction></div>
  return <article className="account-card selfhost-card" aria-label={name}>
    <div className="account-heading"><span className="provider-mark"><Radio /></span><div><h2>{name}</h2><p>{connected ? t('配置已加密保存 · 播放时优先于在线音源') : t('连接自己的音乐服务器，保留原始音质')}</p></div>{connected && <Check aria-label={t('自建音源已连接')} size={20} />}</div>
    <form ref={form} onSubmit={event => {
      event.preventDefault()
      const data = new FormData(event.currentTarget)
      const text = (key: string) => String(data.get(key) || '')
      const config = { kind, baseUrl: text('base'), username: text('username'), password: text('password'), headerName: text('headerName'), headerValue: text('headerValue'), allowInsecure: data.has('insecure') }
      // Submit credentials once; leave no plaintext in inputs or React state.
      for (const key of ['password', 'headerValue']) {
        const input = form.current?.elements.namedItem(key)
        if (input instanceof HTMLInputElement) input.value = ''
      }
      void run(prefix, async () => { await configureSelfhost(config); return t('音源配置已加密保存。可检查连接或搜索导入。') })
    }}>
      <label htmlFor={`${prefix}-base`}>{t('服务器地址')}</label><input id={`${prefix}-base`} name="base" type="url" placeholder="https://music.example.com/" autoComplete="off" required disabled={disabled} />
      {kind === 'opensubsonic' ? <>
        <label htmlFor={`${prefix}-username`}>{t('用户名')}</label><input id={`${prefix}-username`} name="username" autoComplete="off" required disabled={disabled} />
        <label htmlFor={`${prefix}-password`}>{t('服务器密码')}</label><input id={`${prefix}-password`} name="password" type="password" autoComplete="off" required disabled={disabled} />
      </> : <>
        <label htmlFor={`${prefix}-header`}>{t('鉴权头名称（可选）')}</label><input id={`${prefix}-header`} name="headerName" placeholder="Authorization / X-Api-Key" autoComplete="off" disabled={disabled} />
        <label htmlFor={`${prefix}-secret`}>{t('鉴权头内容')}</label><input id={`${prefix}-secret`} name="headerValue" type="password" placeholder="Bearer …" autoComplete="off" disabled={disabled} />
      </>}
      <label className="selfhost-insecure"><input type="checkbox" name="insecure" disabled={disabled} />{t('允许此服务器使用 HTTP（凭据与音频未经传输加密）')}</label>
      <p className="redirect-note">{kind === 'opensubsonic' ? t('填写服务器根地址，可含部署子路径。使用 Subsonic token 认证与原始音频；保存时不联网。') : t('服务需提供 /search 与 /resolve JSON 接口；音频与鉴权限定在同一服务器。保存时不联网。')}</p>
      <div className="account-actions"><GlassAction solid={solid} type="submit" disabled={disabled}>{t('加密保存音源')}</GlassAction><GlassAction solid={solid} type="button" disabled={disabled || !connected} icon={<RefreshCw />} onClick={() => void run(`${prefix}-check`, async () => { const operation = checkSelfhost(kind); registerRequest(operation.requestId); await operation.result; return t('音源连接检查通过。') })}>{t('检查连接')}</GlassAction><GlassAction solid={solid} type="button" disabled={disabled || !connected} icon={<LogOut />} onClick={() => void run(prefix, async () => { await removeCredential(id); return t('音源配置已移除，曲库元数据保留。') })}>{t('移除音源')}</GlassAction>{busy === `${prefix}-check` && cancellation}</div>
    </form>
    <form className="selfhost-import" onSubmit={event => {
      event.preventDefault()
      const text = query.current?.value.trim() || ''
      void run(`${prefix}-import`, async () => { const operation = importSelfhost(kind, text); registerRequest(operation.requestId); const result = await operation.result; return t(`已导入 ${result.data.tracks} 首自建音源曲目，可到曲库播放。`, `Imported ${result.data.tracks} server tracks. Open Library to play.`) })
    }}>
      <label htmlFor={`${prefix}-query`}>{t('搜索服务器并导入前 50 首')}</label><input ref={query} id={`${prefix}-query`} required maxLength={512} disabled={disabled || !connected} placeholder={t('歌曲、艺人或 ISRC')} />
      <div className="account-actions"><GlassAction solid={solid} type="submit" disabled={disabled || !connected}>{t('搜索并导入')}</GlassAction>{busy === `${prefix}-import` && cancellation}</div>
    </form>
  </article>
}
