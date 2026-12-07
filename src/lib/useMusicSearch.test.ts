import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as ipc from './ipc'
import { useMusicSearch } from './useMusicSearch'
import { readSearchHistory, SEARCH_HISTORY_KEY } from './searchHistory'

vi.mock('./ipc', () => ({ isDesktop: vi.fn(() => true), searchYtDlp: vi.fn(), resolveYtDlp: vi.fn() }))
const response: ipc.YtDlpResponse = { requestId: 1, error: null, candidates: [
  { id: 'MeloTest001', title: '原创测试', artist: 'Melo Studio', album: 'Test', durationMs: 120000, webpageUrl: 'https://music.youtube.com/watch?v=MeloTest001' },
] }
function deferred() {
  let resolve!: (value: ipc.YtDlpResponse) => void
  let reject!: (error: Error) => void
  const promise = new Promise<ipc.YtDlpResponse>((done, fail) => { resolve = done; reject = fail })
  return { resolve, reject, promise }
}
beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(ipc.isDesktop).mockReturnValue(true)
  vi.mocked(ipc.searchYtDlp).mockResolvedValue(response)
  vi.mocked(ipc.resolveYtDlp).mockResolvedValue(response)
})

describe('music search intent and local history', () => {
  it('remembers successful terms in MRU order, deduplicates and filters locally without a request', async () => {
    const view = renderHook(useMusicSearch)
    await act(async () => { await view.result.current.submit('  Melo   Studio  ') })
    await act(async () => { await view.result.current.submit('晨光') })
    await act(async () => { await view.result.current.submit('melo studio') })
    expect(view.result.current.history.queries).toEqual(['melo studio', '晨光'])
    act(() => view.result.current.changeQuery('STUDIO'))
    expect(view.result.current.suggestions).toEqual(['melo studio'])
    expect(ipc.searchYtDlp).toHaveBeenCalledTimes(3)
    view.unmount()
    const again = renderHook(useMusicSearch)
    expect(again.result.current.history.queries).toEqual(['melo studio', '晨光'])
    expect(again.result.current.results).toEqual([])
    expect(ipc.searchYtDlp).toHaveBeenCalledTimes(3)
  })

  it('does not retain links, failed searches or empty submissions, and keeps prior results for retry', async () => {
    const { result } = renderHook(useMusicSearch)
    await act(async () => { await result.current.submit('  https://www.youtube.com/watch?v=MeloTest001  ') })
    expect(ipc.resolveYtDlp).toHaveBeenCalledWith('https://www.youtube.com/watch?v=MeloTest001')
    expect(result.current.history.queries).toEqual([])
    vi.mocked(ipc.searchYtDlp).mockResolvedValueOnce({ requestId: 2, candidates: [], error: 'synthetic HTTP 429' })
    await act(async () => { await result.current.submit('Melo Studio') })
    expect(result.current.error).toContain('synthetic HTTP 429')
    expect(result.current.results[0].title).toBe('原创测试')
    expect(result.current.resultQuery).toBe('https://www.youtube.com/watch?v=MeloTest001')
    expect(result.current.history.queries).toEqual([])
    await act(async () => { await result.current.submit() })
    expect(result.current.error).toBeNull()
    expect(result.current.history.queries).toEqual(['Melo Studio'])
    await act(async () => { await result.current.submit('   ') })
    expect(ipc.searchYtDlp).toHaveBeenCalledTimes(2)
  })

  it('ignores results, errors and completion from a request abandoned by typing or a newer submission', async () => {
    const old = deferred(), abandoned = deferred(), latest = deferred()
    vi.mocked(ipc.searchYtDlp).mockReturnValueOnce(old.promise).mockReturnValueOnce(abandoned.promise).mockReturnValueOnce(latest.promise)
    const { result } = renderHook(useMusicSearch)
    act(() => { void result.current.submit('old') })
    act(() => result.current.changeQuery('new'))
    expect(result.current.searching).toBe(false)
    await act(async () => old.resolve(response))
    expect(result.current.results).toEqual([])
    expect(result.current.history.queries).toEqual([])
    act(() => { void result.current.submit('abandoned') })
    act(() => { void result.current.submit('latest') })
    await act(async () => abandoned.reject(new Error('stale failure')))
    expect(result.current.searching).toBe(true)
    expect(result.current.error).toBeNull()
    await act(async () => latest.resolve({ ...response, candidates: [] }))
    expect(result.current.resultQuery).toBe('latest')
    expect(result.current.results).toEqual([])
    expect(result.current.history.queries).toEqual(['latest'])
  })

  it('fences in-flight history writes across clear and opt-out/opt-in, persists opt-out and allows searching', async () => {
    const view = renderHook(useMusicSearch)
    await act(async () => { await view.result.current.submit('Melo Studio') })
    const late = deferred()
    vi.mocked(ipc.searchYtDlp).mockReturnValueOnce(late.promise)
    act(() => { void view.result.current.submit('late') })
    act(() => view.result.current.clearHistory())
    await act(async () => late.resolve(response))
    expect(view.result.current.history.queries).toEqual([])
    const toggled = deferred()
    vi.mocked(ipc.searchYtDlp).mockReturnValueOnce(toggled.promise)
    act(() => { void view.result.current.submit('before opt-out') })
    act(() => { view.result.current.remember(false); view.result.current.remember(true) })
    await act(async () => toggled.resolve(response))
    expect(view.result.current.history.queries).toEqual([])
    act(() => view.result.current.remember(false))
    await act(async () => { await view.result.current.submit('not remembered') })
    expect(view.result.current.results).toHaveLength(1)
    view.unmount()
    const again = renderHook(useMusicSearch)
    expect(again.result.current.history).toEqual({ version: 1, enabled: false, queries: [] })
    expect(localStorage.getItem(SEARCH_HISTORY_KEY)).not.toContain('not remembered')
  })

  it('removes one entry and rejects writes after unmount', async () => {
    const view = renderHook(useMusicSearch)
    await act(async () => { await view.result.current.submit('晨光'); await view.result.current.submit('晚风') })
    act(() => view.result.current.removeHistory('晨光'))
    expect(view.result.current.history.queries).toEqual(['晚风'])
    const late = deferred()
    vi.mocked(ipc.searchYtDlp).mockReturnValueOnce(late.promise)
    act(() => { void view.result.current.submit('unmounted') })
    view.unmount()
    await act(async () => late.resolve(response))
    expect(readSearchHistory().queries).toEqual(['晚风'])
  })

  it('keeps browser preview offline', async () => {
    vi.mocked(ipc.isDesktop).mockReturnValue(false)
    const { result } = renderHook(useMusicSearch)
    await act(async () => { await result.current.submit('Melo Studio') })
    expect(ipc.searchYtDlp).not.toHaveBeenCalled()
    expect(ipc.resolveYtDlp).not.toHaveBeenCalled()
  })
})
