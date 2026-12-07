export const SEARCH_HISTORY_KEY = 'melo-search-history'
const LIMIT = 12
const MAX_BYTES = 16_384
export interface SearchHistory { version: 1; enabled: boolean; queries: string[] }
const empty = (): SearchHistory => ({ version: 1, enabled: true, queries: [] })

// History is an allowlist of short search terms. Page URLs and pasted
// configuration belong only to the current input, never to this preference.
export function historyTerm(value: unknown): string | null {
  if (typeof value !== 'string' || value.length > 240 || /[\u0000-\u001f\u007f]/u.test(value)) return null
  const term = value.trim().replace(/\s+/gu, ' ')
  if (!term || term.length > 120 || /:\/\/|www\.|^[\\/]|^[a-z]:[\\/]|(?:[a-z0-9-]+\.)+[a-z]{2,}(?=[/:?#]|$)|(?:cookie|authorization|token|password|secret)\s*[:=]|bearer\s+|(?:^|[;\s])[\w-]+\s*=/iu.test(term)) return null
  return term
}

export function withHistoryTerm(history: SearchHistory, value: string): SearchHistory {
  const term = historyTerm(value)
  if (!history.enabled || !term) return history
  const key = term.toLowerCase()
  return { ...history, queries: [term, ...history.queries.filter(item => item.toLowerCase() !== key)].slice(0, LIMIT) }
}

export function readSearchHistory(): SearchHistory {
  try {
    const raw = localStorage.getItem(SEARCH_HISTORY_KEY)
    if (!raw || raw.length > MAX_BYTES) return empty()
    const parsed: unknown = JSON.parse(raw)
    if (!parsed || typeof parsed !== 'object') return empty()
    const state = parsed as Partial<SearchHistory>
    if (state.version !== 1 || typeof state.enabled !== 'boolean' || !Array.isArray(state.queries)) return empty()
    let history: SearchHistory = { version: 1, enabled: state.enabled, queries: [] }
    // Bound work even for a corrupted preference. Rebuild in reverse to retain MRU order.
    for (const value of state.queries.slice(0, LIMIT).reverse()) {
      if (typeof value === 'string') history = withHistoryTerm(history, value)
    }
    return history
  } catch { return empty() }
}

export function saveSearchHistory(history: SearchHistory) {
  // Remove first so opt-out/clear can erase previous terms even at quota.
  try { localStorage.removeItem(SEARCH_HISTORY_KEY) } catch { /* Storage may be blocked. */ }
  try { localStorage.setItem(SEARCH_HISTORY_KEY, JSON.stringify(history)) } catch { /* Search still works without persistence. */ }
}
