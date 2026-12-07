import { describe, expect, it, vi } from 'vitest'
import { historyTerm, readSearchHistory, saveSearchHistory, SEARCH_HISTORY_KEY, withHistoryTerm, type SearchHistory } from './searchHistory'

describe('bounded keyword history', () => {
  it('bounds MRU entries and rejects links, pasted secrets, controls and long values', () => {
    let history: SearchHistory = { version: 1, enabled: true, queries: [] }
    for (let i = 0; i < 30; i++) history = withHistoryTerm(history, `原创旋律 ${i}`)
    expect(history.queries).toHaveLength(12)
    expect(history.queries[0]).toBe('原创旋律 29')
    for (const bad of ['https://example.invalid/?token=synthetic', 'www.example.invalid', 'youtube.com/watch?v=MeloTest001', '/tmp/test.mp3', 'C:\\test.mp3', 'Cookie: synthetic', 'Authorization: Bearer synthetic', 'SID=synthetic', 'token=synthetic', 'Bearer synthetic', 'two\nlines', 'x'.repeat(121), {}, null]) {
      expect(historyTerm(bad)).toBeNull()
    }
    expect(historyTerm('AC/DC')).toBe('AC/DC')
    saveSearchHistory(history)
    expect(readSearchHistory()).toEqual(history)
    expect(new Blob([localStorage.getItem(SEARCH_HISTORY_KEY)!]).size).toBeLessThan(16384)
  })

  it('validates version/types/size and cleans untrusted preference entries', () => {
    for (const bad of ['{broken', '[]', '{"version":2,"enabled":true,"queries":[]}', 'x'.repeat(16385), '{"version":1,"enabled":"yes","queries":[]}']) {
      localStorage.setItem(SEARCH_HISTORY_KEY, bad)
      expect(readSearchHistory()).toEqual({ version: 1, enabled: true, queries: [] })
    }
    localStorage.setItem(SEARCH_HISTORY_KEY, JSON.stringify({ version: 1, enabled: true, queries: ['Melo Studio', 'melo studio', null, 'https://example.invalid', '晚风'] }))
    expect(readSearchHistory().queries).toEqual(['Melo Studio', '晚风'])
    localStorage.setItem(SEARCH_HISTORY_KEY, JSON.stringify({ version: 1, enabled: false, queries: ['should be cleared'] }))
    expect(readSearchHistory().queries).toEqual([])
  })

  it('erases previous terms at quota and tolerates blocked storage', () => {
    saveSearchHistory({ version: 1, enabled: true, queries: ['晚风'] })
    const write = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('QuotaExceededError') })
    saveSearchHistory({ version: 1, enabled: false, queries: [] })
    expect(localStorage.getItem(SEARCH_HISTORY_KEY)).toBeNull()
    write.mockRestore()
    const read = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('SecurityError') })
    expect(readSearchHistory().queries).toEqual([])
    read.mockRestore()
  })
})
