import { useEffect, useRef, useState } from 'react'
import { isDesktop, resolveYtDlp, searchYtDlp } from './ipc'
import { readSearchHistory, saveSearchHistory, withHistoryTerm, type SearchHistory } from './searchHistory'
import { translate as t } from './useLanguage'
import type { PlayableTrack } from './usePlayer'

export function useMusicSearch() {
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<PlayableTrack[]>([])
  const [searching, setSearching] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [resultQuery, setResultQuery] = useState<string | null>(null)
  const [history, setHistory] = useState(readSearchHistory)
  const historyRef = useRef(history)
  const historyRevision = useRef(0)
  const operation = useRef(0)
  useEffect(() => () => { operation.current++ }, [])

  function updateHistory(next: SearchHistory) {
    historyRef.current = next
    setHistory(next)
    saveSearchHistory(next)
  }
  function changeQuery(value: string) {
    // Typing is a new intent even before the next submission. A delayed result
    // must not replace the list or announce an error for that abandoned intent.
    operation.current++
    setQuery(value); setSearching(false); setError(null)
  }
  async function submit(value = query) {
    const term = value.trim()
    if (!term || !isDesktop()) return
    const request = ++operation.current
    const revision = historyRevision.current
    setQuery(term); setSearching(true); setError(null)
    try {
      const response = /^https?:\/\//i.test(term) ? await resolveYtDlp(term) : await searchYtDlp(term)
      if (request !== operation.current) return
      if (response.error) throw new Error(response.error)
      setResults(response.candidates.map((track, i) => ({
        key: track.webpageUrl || track.id || String(i), title: track.title,
        artist: track.artist || t('未知艺人'), album: track.album || undefined,
        durationMs: track.durationMs || undefined, url: track.webpageUrl || undefined,
        art: ['art-sunset', 'art-city', 'art-ocean'][i % 3],
      })))
      setResultQuery(term)
      if (revision === historyRevision.current) updateHistory(withHistoryTerm(historyRef.current, term))
    } catch (cause) { if (request === operation.current) setError(String(cause)) }
    finally { if (request === operation.current) setSearching(false) }
  }
  function remember(enabled: boolean) {
    historyRevision.current++
    updateHistory({ version: 1, enabled, queries: [] })
  }
  function clearHistory() {
    historyRevision.current++
    updateHistory({ ...historyRef.current, queries: [] })
  }
  function removeHistory(term: string) {
    historyRevision.current++
    updateHistory({ ...historyRef.current, queries: historyRef.current.queries.filter(item => item !== term) })
  }
  const filter = query.trim().toLowerCase()
  const suggestions = history.queries.filter(item => !filter || item.toLowerCase().includes(filter))
  return { query, changeQuery, results, resultQuery, searching, error, submit, history, suggestions, remember, clearHistory, removeHistory }
}
