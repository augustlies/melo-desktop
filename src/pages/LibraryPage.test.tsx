import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as ipc from '../lib/ipc'
import { LibraryPage } from './LibraryPage'
vi.mock('../lib/ipc', () => ({
  isDesktop: () => true, readLibrary: vi.fn(), loveTrack: vi.fn(), loveTracks: vi.fn(), choosePlaylistFile: vi.fn(), chooseLocalImportFolder: vi.fn(), beginLocalLibraryImport: vi.fn(), cancelLocalImport: vi.fn(), onLocalImportProgress: vi.fn(), onNativeFileDrop: vi.fn(),
  importPlaylistFile: vi.fn(), importPlaylistUrl: vi.fn(), onMatchProgress: vi.fn(),
  beginBackgroundMatch: vi.fn(), cancelBackgroundMatch: vi.fn(), pendingRestore: vi.fn(),
}))
const track: ipc.LibraryTrack = { id: 'one', title: 'Song', artist: 'Artist', album: 'Album', durationMs: 180000, isrc: 'USAAA1234567', loved: false, matchStatus: 'unmatched' }
const library: ipc.LibraryData = { playlists: [{ id: 'list', name: 'Imported', platform: 'csv', count: 1, pinned: false }], tracks: [track] }
let progress: (event: ipc.MatchProgress) => void
let localProgress: (event: ipc.LocalImportProgress) => void
let nativeDrop: (event: ipc.NativeFileDrop) => void
const props = { solid: true, currentKey: '', onSelect: vi.fn(), onQueue: vi.fn(), previewTracks: [] }
beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(ipc.pendingRestore).mockResolvedValue({ requestId: 1, data: null })
  vi.mocked(ipc.readLibrary).mockResolvedValue({ requestId: 1, data: library })
  vi.mocked(ipc.onLocalImportProgress).mockImplementation(async callback => { localProgress = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.onNativeFileDrop).mockImplementation(async callback => { nativeDrop = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.onMatchProgress).mockImplementation(async callback => { progress = callback; return vi.fn<() => void>() })
  vi.mocked(ipc.loveTrack).mockResolvedValue({ requestId: 2, data: null })
  vi.mocked(ipc.loveTracks).mockResolvedValue({ requestId: 3, data: 1 })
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
  it('selects visible tracks and commits a batch like transaction', async () => {
    const second = { ...track, id: 'two', title: 'Second Song' }
    vi.mocked(ipc.readLibrary).mockResolvedValue({ requestId: 1, data: { ...library, tracks: [track, second] } })
    const onLove = vi.fn()
    render(<LibraryPage {...props} onLove={onLove} />)
    await screen.findByText('Second Song')
    fireEvent.click(screen.getByRole('checkbox', { name: '选择 Song' }))
    fireEvent.click(screen.getByRole('checkbox', { name: '选择 Second Song' }))
    expect(screen.getByText('已选 2 首')).toBeVisible()
    fireEvent.click(screen.getByRole('button', { name: '批量喜欢' }))
    await waitFor(() => expect(ipc.loveTracks).toHaveBeenCalledWith(['one', 'two'], true))
    expect(screen.getByText('已喜欢 2 首曲目。')).toBeVisible()
    expect(screen.queryAllByRole('checkbox', { checked: true })).toHaveLength(0)
    expect(onLove).toHaveBeenCalledTimes(2)
    expect(props.onSelect).not.toHaveBeenCalled()
    expect(props.onQueue).not.toHaveBeenCalled()
  })
  it('keeps selection after a failed batch and serializes single and batch likes', async () => {
    let fail!: (error: Error) => void
    vi.mocked(ipc.loveTracks).mockReturnValue(new Promise((_, reject) => { fail = reject }))
    render(<LibraryPage {...props} />)
    await screen.findByText('Song')
    fireEvent.click(screen.getByRole('button', { name: '全选当前结果' }))
    fireEvent.click(screen.getByRole('button', { name: '批量喜欢' }))
    fireEvent.click(screen.getByRole('button', { name: '批量喜欢' }))
    expect(screen.getByRole('button', { name: '喜欢' })).toBeDisabled()
    expect(ipc.loveTracks).toHaveBeenCalledTimes(1)
    await act(async () => fail(new Error('synthetic transaction failed')))
    expect(screen.getByRole('alert')).toHaveTextContent('synthetic transaction failed')
    expect(screen.getByRole('checkbox', { name: '选择 Song' })).toBeChecked()
    expect(screen.getByRole('button', { name: '喜欢' })).not.toHaveClass('liked')
  })
  it('preserves new selections and latest callbacks when a pending batch finishes', async () => {
    let finish!: (value: ipc.LibraryResponse<number>) => void
    vi.mocked(ipc.loveTracks).mockReturnValue(new Promise(resolve => { finish = resolve }))
    const oldLove = vi.fn(), newLove = vi.fn()
    const view = render(<LibraryPage {...props} onLove={oldLove} />)
    await screen.findByText('Song')
    fireEvent.click(screen.getByRole('button', { name: '全选当前结果' }))
    fireEvent.click(screen.getByRole('button', { name: '批量喜欢' }))
    fireEvent.click(screen.getByRole('button', { name: '清除选择' }))
    fireEvent.click(screen.getByRole('checkbox', { name: '选择 Song' }))
    view.rerender(<LibraryPage {...props} onLove={newLove} />)
    await act(async () => finish({ requestId: 5, data: 1 }))
    expect(screen.getByRole('checkbox', { name: '选择 Song' })).toBeChecked()
    expect(newLove).toHaveBeenCalledWith(expect.objectContaining({ libraryId: 'one' }), true)
    expect(oldLove).not.toHaveBeenCalled()
  })
  it('does not publish batch results after unmount', async () => {
    let finish!: (value: ipc.LibraryResponse<number>) => void
    vi.mocked(ipc.loveTracks).mockReturnValue(new Promise(resolve => { finish = resolve }))
    const onLove = vi.fn()
    const view = render(<LibraryPage {...props} onLove={onLove} />)
    await screen.findByText('Song')
    fireEvent.click(screen.getByRole('button', { name: '全选当前结果' }))
    fireEvent.click(screen.getByRole('button', { name: '批量喜欢' }))
    view.unmount()
    await act(async () => finish({ requestId: 5, data: 1 }))
    expect(onLove).not.toHaveBeenCalled()
  })
  it('reloads the current playlist if navigation crosses a pending batch write', async () => {
    let finish!: (value: ipc.LibraryResponse<number>) => void
    vi.mocked(ipc.loveTracks).mockReturnValue(new Promise(resolve => { finish = resolve }))
    render(<LibraryPage {...props} />)
    await screen.findByText('Song')
    fireEvent.click(screen.getByRole('button', { name: '全选当前结果' }))
    fireEvent.click(screen.getByRole('button', { name: '批量喜欢' }))
    fireEvent.click(screen.getByRole('button', { name: '我喜欢的' }))
    await waitFor(() => expect(ipc.readLibrary).toHaveBeenCalledWith('loved'))
    vi.mocked(ipc.readLibrary).mockResolvedValue({ requestId: 6, data: { ...library, tracks: [{ ...track, loved: true }] } })
    await act(async () => finish({ requestId: 5, data: 1 }))
    expect(ipc.readLibrary).toHaveBeenLastCalledWith('loved')
    expect(screen.getByRole('button', { name: '喜欢' })).toHaveClass('liked')
  })
  it('plays selected tracks in list order and clears selection when filtering', async () => {
    const second = { ...track, id: 'two', title: 'Second Song' }
    vi.mocked(ipc.readLibrary).mockResolvedValue({ requestId: 1, data: { ...library, tracks: [track, second] } })
    render(<LibraryPage {...props} />)
    await screen.findByText('Second Song')
    fireEvent.click(screen.getByRole('checkbox', { name: '选择 Second Song' }))
    fireEvent.click(screen.getByRole('checkbox', { name: '选择 Song' }))
    fireEvent.click(screen.getByRole('button', { name: '播放选中' }))
    expect(props.onQueue).toHaveBeenCalledWith([expect.objectContaining({ key: 'one' }), expect.objectContaining({ key: 'two' })])
    expect(props.onSelect).toHaveBeenCalledWith(expect.objectContaining({ key: 'one' }))
    fireEvent.click(screen.getByRole('button', { name: '全选当前结果' }))
    fireEvent.change(screen.getByLabelText('筛选曲库'), { target: { value: 'Second' } })
    expect(screen.getByRole('checkbox', { name: '选择 Second Song' })).not.toBeChecked()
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

it('imports a local folder with bounded progress and preserves the playlist response', async () => {
  vi.mocked(ipc.chooseLocalImportFolder).mockResolvedValue('/music/Originals')
  vi.mocked(ipc.beginLocalLibraryImport).mockImplementation(() => ({ requestId: 31, result: (async () => {
    localProgress?.({ requestId: 31, discovered: 120, processed: 24, imported: 23, skipped: 1 })
    return { requestId: 31, data: { playlistId: 'local', tracks: 23, skipped: 1, warnings: ['bad.mp3'] } }
  })() }))
  vi.mocked(ipc.readLibrary).mockResolvedValue({ requestId: 1, data: { playlists: [{ id: 'local', name: '本地音乐', platform: 'local', count: 23, pinned: false }], tracks: [] } })
  render(<LibraryPage {...props} />)
  await screen.findByRole('heading', { name: '你的音乐，在这里。' })
  fireEvent.click(screen.getByRole('button', { name: '导入本地文件夹' }))
  await waitFor(() => expect(ipc.beginLocalLibraryImport).toHaveBeenCalledWith(['/music/Originals']))
  expect(screen.getByText(/已导入 23 首本地音乐/)).toBeVisible()
  await act(async () => localProgress({ requestId: 30, discovered: 800, processed: 800, imported: 800, skipped: 0 }))
  expect(screen.getByText(/已导入 23 首本地音乐/)).toBeVisible()
  expect(ipc.readLibrary).toHaveBeenCalledWith('local')
})

it('cancels the active native import by its exact IPC request ID', async () => {
  vi.mocked(ipc.chooseLocalImportFolder).mockResolvedValue('/music/Long Import')
  vi.mocked(ipc.cancelLocalImport).mockResolvedValue(undefined)
  let fail!: (error: string) => void
  vi.mocked(ipc.beginLocalLibraryImport).mockReturnValue({ requestId: 47, result: new Promise((_, reject) => { fail = reject }) })
  render(<LibraryPage {...props} />)
  await screen.findByRole('heading', { name: '你的音乐，在这里。' })
  fireEvent.click(screen.getByRole('button', { name: '导入本地文件夹' }))
  await waitFor(() => expect(ipc.beginLocalLibraryImport).toHaveBeenCalledWith(['/music/Long Import']))
  await act(async () => localProgress({ requestId: 47, discovered: 2000, processed: 30, imported: 30, skipped: 0 }))
  fireEvent.click(screen.getByRole('button', { name: '停止导入' }))
  expect(ipc.cancelLocalImport).toHaveBeenCalledWith(47)
  expect(screen.getByRole('button', { name: '导入本地文件夹' })).toBeDisabled()
  expect(screen.getByRole('button', { name: '停止导入' })).toBeDisabled()
  expect(screen.queryByText('已取消本地导入，曲库未改动。')).not.toBeInTheDocument()
  await act(async () => fail('操作已取消；曲库未改动'))
  expect(screen.getByText('已取消本地导入，曲库未改动。')).toBeVisible()
  expect(screen.getByRole('button', { name: '导入本地文件夹' })).toBeEnabled()
  await act(async () => localProgress({ requestId: 47, discovered: 2000, processed: 2000, imported: 2000, skipped: 0 }))
  expect(screen.queryByText(/本地导入中/)).not.toBeInTheDocument()
  expect(ipc.readLibrary).toHaveBeenCalledTimes(1)
})

it('reports committed metadata when cancellation arrives after the commit and ignores late cancel errors', async () => {
  vi.mocked(ipc.chooseLocalImportFolder).mockResolvedValue('/music/Originals')
  let finish!: (value: ipc.LibraryResponse<ipc.LocalImportSummary>) => void
  let cancelFail!: (error: string) => void
  vi.mocked(ipc.beginLocalLibraryImport).mockReturnValue({ requestId: 48, result: new Promise(resolve => { finish = resolve }) })
  vi.mocked(ipc.cancelLocalImport).mockReturnValue(new Promise((_, reject) => { cancelFail = reject }))
  render(<LibraryPage {...props} />)
  fireEvent.click(screen.getByRole('button', { name: '导入本地文件夹' }))
  await waitFor(() => expect(ipc.beginLocalLibraryImport).toHaveBeenCalled())
  await act(async () => localProgress({ requestId: 48, discovered: 1, processed: 1, imported: 1, skipped: 0 }))
  fireEvent.click(screen.getByRole('button', { name: '停止导入' }))
  await act(async () => finish({ requestId: 48, data: { playlistId: 'committed', tracks: 1, skipped: 0, warnings: [] } }))
  expect(screen.getByText('已导入 1 首本地音乐。')).toBeVisible()
  expect(ipc.readLibrary).toHaveBeenCalledWith('committed')
  await act(async () => cancelFail('late cancellation IPC failure'))
  expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  expect(screen.queryByText('已取消本地导入，曲库未改动。')).not.toBeInTheDocument()
})

it('does not start an import from a chooser that resolves after unmount', async () => {
  let choose!: (folder: string) => void
  vi.mocked(ipc.chooseLocalImportFolder).mockReturnValue(new Promise(resolve => { choose = resolve }))
  const view = render(<LibraryPage {...props} />)
  fireEvent.click(screen.getByRole('button', { name: '导入本地文件夹' }))
  view.unmount()
  await act(async () => choose('/music/Originals'))
  expect(ipc.beginLocalLibraryImport).not.toHaveBeenCalled()
})

it('imports native dropped files and folders once, preserving playback and excluding overlapping work', async () => {
  let finish!: (value: ipc.LibraryResponse<ipc.LocalImportSummary>) => void
  vi.mocked(ipc.beginLocalLibraryImport).mockReturnValue({ requestId: 55, result: new Promise(resolve => { finish = resolve }) })
  render(<LibraryPage {...props} />)
  await screen.findByText('Song')
  await act(async () => nativeDrop({ type: 'enter' }))
  expect(screen.getByText('松开，带入你的音乐')).toBeVisible()
  await act(async () => {
    nativeDrop({ type: 'drop', paths: ['/music/蓝色 时刻', '/music/one.wav'] })
    nativeDrop({ type: 'drop', paths: ['/music/another.wav'] })
  })
  expect(ipc.beginLocalLibraryImport).toHaveBeenCalledExactlyOnceWith(['/music/蓝色 时刻', '/music/one.wav'])
  expect(ipc.chooseLocalImportFolder).not.toHaveBeenCalled()
  expect(screen.queryByText('松开，带入你的音乐')).not.toBeInTheDocument()
  expect(screen.getByRole('button', { name: '导入 CSV / M3U' })).toBeDisabled()
  await act(async () => finish({ requestId: 55, data: { playlistId: 'dropped', tracks: 2, skipped: 0, warnings: [] } }))
  expect(screen.getByText('已导入 2 首本地音乐。')).toBeVisible()
  expect(ipc.readLibrary).toHaveBeenCalledWith('dropped')
  expect(props.onSelect).not.toHaveBeenCalled()
  expect(props.onQueue).not.toHaveBeenCalled()
})

it('ignores native drops while choosing a playlist and browser drops never start local imports', async () => {
  let choose!: (file: string | null) => void
  vi.mocked(ipc.choosePlaylistFile).mockReturnValue(new Promise(resolve => { choose = resolve }))
  const view = render(<LibraryPage {...props} />)
  await screen.findByText('Song')
  fireEvent.click(screen.getByRole('button', { name: '导入 CSV / M3U' }))
  await act(async () => nativeDrop({ type: 'drop', paths: ['/music/one.wav'] }))
  expect(ipc.beginLocalLibraryImport).not.toHaveBeenCalled()
  await act(async () => choose(null))
  const drop = new Event('drop', { bubbles: true, cancelable: true })
  fireEvent(view.container.querySelector('section')!, drop)
  expect(drop.defaultPrevented).toBe(true)
  expect(ipc.beginLocalLibraryImport).not.toHaveBeenCalled()
})

it('suspends native drops in mini mode while retaining the current library filter and mounted state', async () => {
  const view = render(<LibraryPage {...props} />)
  await screen.findByText('Song')
  const filter = screen.getByRole('textbox', { name: '筛选曲库' })
  fireEvent.change(filter, { target: { value: 'Artist' } })
  view.rerender(<LibraryPage {...props} suspended />)
  await act(async () => { nativeDrop({ type: 'enter' }); nativeDrop({ type: 'drop', paths: ['/music/one.wav'] }) })
  expect(ipc.beginLocalLibraryImport).not.toHaveBeenCalled()
  expect(screen.queryByText('松开，带入你的音乐')).not.toBeInTheDocument()
  view.rerender(<LibraryPage {...props} />)
  expect(screen.getByRole('textbox', { name: '筛选曲库' })).toBe(filter)
  expect(filter).toHaveValue('Artist')
})
