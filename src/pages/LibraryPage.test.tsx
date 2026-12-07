import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as ipc from '../lib/ipc'
import { LibraryPage } from './LibraryPage'
vi.mock('../lib/ipc', () => ({
  isDesktop: () => true, readLibrary: vi.fn(), loveTrack: vi.fn(), choosePlaylistFile: vi.fn(),
  importPlaylistFile: vi.fn(), importPlaylistUrl: vi.fn(), onMatchProgress: vi.fn(),
  beginBackgroundMatch: vi.fn(), cancelBackgroundMatch: vi.fn(), pendingRestore: vi.fn(),
}))
const track: ipc.LibraryTrack = { id: 'one', title: 'Song', artist: 'Artist', album: 'Album', durationMs: 180000, isrc: 'USAAA1234567', loved: false, matchStatus: 'unmatched' }
const library: ipc.LibraryData = { playlists: [{ id: 'list', name: 'Imported', platform: 'csv', count: 1, pinned: false }], tracks: [track] }
let progress: (event: ipc.MatchProgress) => void
const props = { solid: true, currentKey: '', onSelect: vi.fn(), onQueue: vi.fn(), previewTracks: [] }
beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(ipc.pendingRestore).mockResolvedValue({ requestId: 1, data: null })
  vi.mocked(ipc.readLibrary).mockResolvedValue({ requestId: 1, data: library })
  vi.mocked(ipc.onMatchProgress).mockImplementation(async callback => { progress = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.loveTrack).mockResolvedValue({ requestId: 2, data: null })
})
describe('persistent library', () => {
  it('imports a file, reads its ordered playlist and only matches when requested or played', async () => {
    vi.mocked(ipc.choosePlaylistFile).mockResolvedValue('/tmp/music.csv')
    vi.mocked(ipc.importPlaylistFile).mockResolvedValue({ requestId: 3, data: { playlistId: 'list', tracks: 1 } })
    render(<LibraryPage {...props} />)
    await screen.findByText('Song')
    fireEvent.click(screen.getByRole('button', { name: '导入 CSV / M3U' }))
    await waitFor(() => expect(ipc.readLibrary).toHaveBeenCalledWith('list'))
    expect(ipc.importPlaylistFile).toHaveBeenCalledWith('/tmp/music.csv')
    expect(ipc.beginBackgroundMatch).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('group', { name: 'Song - Artist' }))
    expect(props.onSelect).toHaveBeenCalledWith(expect.objectContaining({ libraryId: 'one' }))
    expect(props.onQueue).toHaveBeenCalledWith([expect.objectContaining({ libraryId: 'one' })])
    fireEvent.click(screen.getByRole('button', { name: '喜欢' }))
    await waitFor(() => expect(ipc.loveTrack).toHaveBeenCalledWith('one', true))
    expect(screen.getByRole('button', { name: '喜欢' })).toHaveClass('liked')
  })
  it('discards an old playlist response after selecting a newer playlist', async () => {
    let old!: (value: ipc.LibraryResponse<ipc.LibraryData>) => void
    vi.mocked(ipc.readLibrary).mockImplementation(id => id === 'list' ? new Promise(resolve => { old = resolve }) : Promise.resolve({ requestId: 1, data: id === 'loved' ? { playlists: library.playlists, tracks: [{ ...track, title: 'New result' }] } : library }))
    render(<LibraryPage {...props} />)
    await screen.findByText('Song')
    fireEvent.click(screen.getByRole('button', { name: /Imported/ }))
    fireEvent.click(screen.getByRole('button', { name: '我喜欢的' }))
    await screen.findByText('New result')
    await act(async () => old({ requestId: 1, data: library }))
    expect(screen.queryByText('Song')).not.toBeInTheDocument()
  })
  it('reports link failures, rejects old background events and refreshes after completion', async () => {
    vi.mocked(ipc.importPlaylistUrl).mockRejectedValue(new Error('请先登录 Spotify'))
    vi.mocked(ipc.beginBackgroundMatch).mockReturnValue({ requestId: 20, result: Promise.resolve(null) })
    render(<LibraryPage {...props} />)
    await screen.findByText('Song')
    fireEvent.change(screen.getByLabelText('歌单链接'), { target: { value: 'https://open.spotify.com/playlist/test' } })
    fireEvent.click(screen.getByRole('button', { name: '带入曲库' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('请先登录 Spotify')
    fireEvent.click(screen.getByRole('button', { name: '后台补齐音源' }))
    await act(async () => progress({ requestId: 19, completed: 5, total: 5, running: true }))
    expect(screen.queryByText(/静默匹配中/)).not.toBeInTheDocument()
    await act(async () => progress({ requestId: 20, completed: 1, total: 2, running: true }))
    expect(screen.getByRole('button', { name: '停止补齐' })).toBeVisible()
    await act(async () => progress({ requestId: 20, completed: 2, total: 2, running: false }))
    expect(ipc.readLibrary).toHaveBeenCalledTimes(2)
  })
})
