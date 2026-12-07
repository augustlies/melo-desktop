import { StrictMode } from 'react'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'
import { SpeedDial } from './SpeedDial'
import * as ipc from '../lib/ipc'

vi.mock('../lib/ipc', () => ({ isDesktop: () => true, readPlaylists: vi.fn(), setPinnedPlaylists: vi.fn() }))
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(ipc.readPlaylists).mockResolvedValue({ requestId: 1, data: [
    { id: 'a', name: 'Evening', platform: 'csv', count: 2, pinned: true },
    { id: 'b', name: 'Morning', platform: 'local', count: 3, pinned: false },
  ] })
  vi.mocked(ipc.setPinnedPlaylists).mockResolvedValue({ requestId: 2, data: null })
})
it('pins, reorders and opens the saved playlist rather than playing a demo track', async () => {
  const open = vi.fn()
  render(<SpeedDial solid onOpen={open} onPreview={vi.fn()} />)
  fireEvent.click(await screen.findByRole('button', { name: /Evening/ }))
  expect(open).toHaveBeenCalledWith('a')
  fireEvent.click(screen.getByRole('button', { name: '管理固定' }))
  fireEvent.click(screen.getByRole('button', { name: 'Morning' }))
  await waitFor(() => expect(ipc.setPinnedPlaylists).toHaveBeenLastCalledWith(['a', 'b']))
  fireEvent.click(await screen.findByRole('button', { name: '左移 Morning' }))
  await waitFor(() => expect(ipc.setPinnedPlaylists).toHaveBeenLastCalledWith(['b', 'a']))
  await waitFor(() => expect(screen.getAllByRole('button', { name: /取消固定/ })[0]).toHaveAccessibleName('取消固定 Morning'))
})
it('keeps the last committed order on failure and prevents overlapping writes', async () => {
  let reject!: (cause: Error) => void
  vi.mocked(ipc.setPinnedPlaylists).mockReturnValue(new Promise((_resolve, fail) => { reject = fail }))
  render(<SpeedDial solid onOpen={vi.fn()} onPreview={vi.fn()} />)
  await screen.findByRole('button', { name: /Evening/ })
  fireEvent.click(screen.getByRole('button', { name: '管理固定' }))
  fireEvent.click(screen.getByRole('button', { name: 'Morning' }))
  expect(screen.getByRole('button', { name: '取消固定 Evening' })).toBeDisabled()
  reject(new Error('write failed'))
  await screen.findByRole('alert')
  expect(screen.queryByRole('button', { name: '取消固定 Morning' })).not.toBeInTheDocument()
  expect(screen.getByRole('button', { name: '取消固定 Evening' })).toBeEnabled()
})
it('ignores an older summary response after StrictMode remounts the effect', async () => {
  let resolveOld!: (value: ipc.LibraryResponse<ipc.LibraryPlaylist[]>) => void
  vi.mocked(ipc.readPlaylists)
    .mockImplementationOnce(() => new Promise(resolve => { resolveOld = resolve }))
    .mockResolvedValueOnce({ requestId: 2, data: [{ id: 'b', name: 'New pins', platform: 'csv', count: 1, pinned: true }] })
  render(<StrictMode><SpeedDial solid onOpen={vi.fn()} onPreview={vi.fn()} /></StrictMode>)
  await screen.findByRole('button', { name: /New pins/ })
  await act(async () => resolveOld({ requestId: 1, data: [{ id: 'a', name: 'Stale pins', platform: 'csv', count: 1, pinned: true }] }))
  expect(screen.queryByRole('button', { name: /Stale pins/ })).not.toBeInTheDocument()
  expect(screen.getByRole('button', { name: /New pins/ })).toBeInTheDocument()
})
