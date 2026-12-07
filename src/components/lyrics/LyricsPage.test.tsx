import { StrictMode } from 'react'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'
import { LyricsPage } from './LyricsPage'
import * as ipc from '../../lib/ipc'
import type { PlayableTrack } from '../../lib/usePlayer'
vi.mock('../../lib/ipc', async importOriginal => ({ ...await importOriginal<typeof ipc>(), isDesktop: () => true, lookupLyrics: vi.fn() }))
const lookup = vi.mocked(ipc.lookupLyrics)
const track = (key: string): PlayableTrack => ({ key, libraryId: key, title: key, artist: 'Original artist', art: 'art-sunset' })
const response = (text: string) => ({ requestId: 1, data: { lyrics: { provider: 'local', format: 'plain', lines: [{ text, startMs: null, endMs: null, words: [], translation: null }] }, diagnostics: [] } })
const props = { clock: { current: { positionMs: 0, at: 0, playing: false, durationMs: 10000 } }, artwork: '/artwork/dusk.svg', onSeek: vi.fn(), reducedMotion: true }
beforeEach(() => { lookup.mockReset() })
it('discards previous track and StrictMode responses while network lookup remains explicit', async () => {
  const pending: ((value: ReturnType<typeof response>) => void)[] = []
  lookup.mockImplementation(() => new Promise(resolve => pending.push(resolve)))
  const { rerender } = render(<StrictMode><LyricsPage {...props} track={track('old')} /></StrictMode>)
  expect(lookup.mock.calls.every(call => call[1] === false)).toBe(true)
  rerender(<StrictMode><LyricsPage {...props} track={track('new')} /></StrictMode>)
  await act(async () => pending.at(-1)!(response('Newest lyric')))
  expect(screen.getByText('Newest lyric')).toBeVisible()
  await act(async () => { pending.slice(0, -1).forEach(resolve => resolve(response('Old lyric'))) })
  expect(screen.queryByText('Old lyric')).not.toBeInTheDocument()
  expect(screen.getByText('Newest lyric')).toBeVisible()
})
it('only asks remote providers on the explicit action and displays their diagnostics', async () => {
  lookup.mockResolvedValue({ requestId: 1, data: { lyrics: null, diagnostics: [] } })
  render(<LyricsPage {...props} track={track('one')} />)
  await waitFor(() => expect(screen.getByRole('button', { name: '联网寻找歌词' })).toBeEnabled())
  expect(lookup).toHaveBeenCalledExactlyOnceWith('one', false)
  lookup.mockResolvedValue({ requestId: 2, data: { lyrics: null, diagnostics: ['Synthetic provider failure'] } })
  fireEvent.click(screen.getByRole('button', { name: '联网寻找歌词' }))
  await waitFor(() => expect(lookup).toHaveBeenLastCalledWith('one', true))
  fireEvent.click(screen.getByText('歌词来源详情'))
  expect(screen.getByText('Synthetic provider failure')).toBeVisible()
})
