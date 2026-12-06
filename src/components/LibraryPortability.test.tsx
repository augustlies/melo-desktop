import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'
import * as ipc from '../lib/ipc'
import { LibraryPortability } from './LibraryPortability'

vi.mock('../lib/ipc', () => ({ isDesktop: () => true, chooseExportFile: vi.fn(), exportMetadata: vi.fn(), chooseBackupFile: vi.fn(), inspectBackup: vi.fn(), stageRestore: vi.fn(), pendingRestore: vi.fn() }))
const summary: ipc.BackupSummary = { tracks: 3, playlists: 1, loved: 2, banned: 1, history: 4, sha256: 'checked-digest' }
beforeEach(() => {
  vi.resetAllMocks()
  vi.mocked(ipc.pendingRestore).mockResolvedValue({ requestId: 1, data: null })
  vi.mocked(ipc.exportMetadata).mockResolvedValue({ requestId: 2, data: null })
})
function expand() { fireEvent.click(screen.getByText('备份与迁移')); screen.getByText('备份与迁移').closest('details')!.open = true }
it('keeps the playlist chosen at export start and handles a cancelled save dialog', async () => {
  let choose!: (value: string | null) => void
  vi.mocked(ipc.chooseExportFile).mockImplementationOnce(() => new Promise(resolve => { choose = resolve }))
  const view = render(<LibraryPortability solid playlist="first" />); expand()
  fireEvent.click(screen.getByRole('button', { name: '导出 CSV' }))
  view.rerender(<LibraryPortability solid playlist="second" />)
  await act(async () => { choose('/export/list.csv') })
  await waitFor(() => expect(ipc.exportMetadata).toHaveBeenCalledWith('/export/list.csv', 'csv', 'first'))
  vi.mocked(ipc.chooseExportFile).mockResolvedValueOnce(null)
  fireEvent.click(screen.getByRole('button', { name: '导出 M3U8' }))
  await waitFor(() => expect(screen.getByRole('button', { name: '导出 M3U8' })).toBeEnabled())
  expect(ipc.exportMetadata).toHaveBeenCalledTimes(1)
})
it('requires inspecting and explicit confirmation before staging, and can cancel a staged restore', async () => {
  vi.mocked(ipc.chooseBackupFile).mockResolvedValue('/export/library.json')
  vi.mocked(ipc.inspectBackup).mockResolvedValue({ requestId: 2, data: summary })
  vi.mocked(ipc.stageRestore).mockResolvedValue({ requestId: 3, data: summary })
  render(<LibraryPortability solid playlist={null} />); expand()
  fireEvent.click(screen.getByRole('button', { name: '从 JSON 恢复' }))
  expect(await screen.findByRole('dialog', { name: '恢复你的音乐收藏' })).toBeVisible()
  expect(ipc.stageRestore).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('button', { name: '确认下次启动恢复' }))
  await waitFor(() => expect(ipc.stageRestore).toHaveBeenCalledWith('/export/library.json', 'checked-digest'))
  expect(await screen.findByText(/恢复已准备好/)).toBeVisible()
  fireEvent.click(screen.getByRole('button', { name: '取消待恢复备份' }))
  expect(await screen.findByText('已取消恢复，当前曲库保留。')).toBeVisible()
  expect(ipc.pendingRestore).toHaveBeenLastCalledWith(true)
})
it('does not inspect or export after leaving the page while a native chooser is open', async () => {
  let choose!: (value: string | null) => void
  vi.mocked(ipc.chooseBackupFile).mockImplementation(() => new Promise(resolve => { choose = resolve }))
  const view = render(<LibraryPortability solid playlist={null} />); expand()
  fireEvent.click(screen.getByRole('button', { name: '从 JSON 恢复' }))
  view.unmount()
  await act(async () => { choose('/export/library.json') })
  expect(ipc.inspectBackup).not.toHaveBeenCalled()
})
