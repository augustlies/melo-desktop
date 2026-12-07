import { Clock3, Search, X } from 'lucide-react'
import type { RefObject } from 'react'
import { isDesktop } from '../lib/ipc'
import { useLanguage } from '../lib/useLanguage'
import type { useMusicSearch } from '../lib/useMusicSearch'
import './SearchPage.css'

export function SearchPage({ search, input }: { search: ReturnType<typeof useMusicSearch>; input: RefObject<HTMLInputElement | null> }) {
  const { t } = useLanguage()
  return <section className="search-page">
    <span className="kicker">{t('循着旋律，找到你想听的')}</span><h1>{t('搜索音乐')}</h1>
    <form className="search-form" onSubmit={event => { event.preventDefault(); if (!search.searching) void search.submit() }}>
      <Search size={20} aria-hidden="true" />
      <input ref={input} type="text" enterKeyHint="search" autoComplete="off" spellCheck={false} aria-label={t('歌曲、艺人或链接')} placeholder={t('歌曲、艺人，或粘贴 YouTube / B 站链接')} value={search.query} onChange={event => search.changeQuery(event.target.value)} />
      <button disabled={!isDesktop() || search.searching || !search.query.trim()}>{t(search.searching ? '搜索中…' : '搜索')}</button>
    </form>
    <div className="search-history-heading"><h2>{t('最近搜索')}</h2><div className="search-history-actions">
      <label><input type="checkbox" checked={search.history.enabled} onChange={event => search.remember(event.target.checked)} />{t('记住搜索')}</label>
      <button className="text-button" disabled={!search.history.queries.length} onClick={search.clearHistory}>{t('清空历史')}</button>
    </div></div>
    {search.suggestions.length > 0 ? <ul className="search-history" aria-label={t('最近搜索')}>
      {search.suggestions.map(term => <li key={term}>
        <button className="history-search" disabled={!isDesktop()} onClick={() => void search.submit(term)}><Clock3 size={14} aria-hidden="true" /><span>{term}</span></button>
        <button className="history-remove" aria-label={`${t('移除搜索记录')} ${term}`} onClick={() => search.removeHistory(term)}><X size={14} aria-hidden="true" /></button>
      </li>)}
    </ul> : <p className="search-history-note">{t(!search.history.enabled ? '搜索历史已关闭' : search.history.queries.length ? '没有匹配的搜索记录' : '喜欢的旋律，下次一键找回。')}</p>}
    <p className="search-privacy">{t('仅在本机记住最近 12 个搜索词，不保存链接。关闭会清空历史。')}</p>
    {!isDesktop() && <p className="empty-note">{t('在桌面应用中搜索并播放你的音乐。')}</p>}
    <div role="status" className="search-status" aria-live="polite">
      {search.searching ? t('正在寻找你的音乐…') : search.resultQuery !== null ? <>{t('搜索结果')} · <bdi>{search.resultQuery}</bdi> · {search.results.length} {t('首结果')}</> : t('输入歌名、艺人或链接，开始探索。')}
    </div>
    {search.error && <div className="search-error"><p role="alert">{search.error}</p><button className="text-button" onClick={() => void search.submit()}>{t('重试')}</button></div>}
    {!search.searching && !search.error && search.resultQuery !== null && !search.results.length && <p className="empty-note">{t('没有找到音乐，试试更短的歌名或艺人。')}</p>}
  </section>
}
