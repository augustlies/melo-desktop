import { act, fireEvent, render, renderHook, screen } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import * as ipc from '../lib/ipc'
import { useAppUpdates, UpdateNotice, UpdateSettings } from './AppUpdates'
vi.mock('../lib/ipc', () => ({ isDesktop: () => true, getUpdatePreferences: vi.fn(), checkForUpdates: vi.fn(), installPreparedUpdate: vi.fn() }))
const idle = { requestId: 1, enabled: true, readyVersion: null }
beforeEach(() => {
  vi.resetAllMocks(); vi.useFakeTimers()
  vi.mocked(ipc.getUpdatePreferences).mockImplementation(async enabled => ({ ...idle, enabled: enabled ?? true }))
  vi.mocked(ipc.checkForUpdates).mockResolvedValue(idle)
})
afterEach(() => vi.useRealTimers())
it('checks at startup and six hours, then honors durable opt-out and clears timers on unmount', async () => {
  const hook = renderHook(useAppUpdates)
  await act(async () => {})
  expect(ipc.checkForUpdates).toHaveBeenCalledTimes(1)
  await act(async () => { await vi.advanceTimersByTimeAsync(6 * 60 * 60 * 1000 - 1) })
  expect(ipc.checkForUpdates).toHaveBeenCalledTimes(1)
  await act(async () => { await vi.advanceTimersByTimeAsync(1) })
  expect(ipc.checkForUpdates).toHaveBeenCalledTimes(2)
  await act(async () => { hook.result.current.toggle(false) })
  expect(ipc.getUpdatePreferences).toHaveBeenLastCalledWith(false)
  await act(async () => { await vi.advanceTimersByTimeAsync(6 * 60 * 60 * 1000) })
  expect(ipc.checkForUpdates).toHaveBeenCalledTimes(2)
  hook.unmount()
  expect(vi.getTimerCount()).toBe(0)
})
it('rejects late downloaded state after opt-out and does not duplicate an active download', async () => {
  let done!: (status: ipc.UpdateStatus) => void
  vi.mocked(ipc.checkForUpdates).mockReturnValueOnce(new Promise(resolve => { done = resolve }))
  const hook = renderHook(useAppUpdates)
  await act(async () => {})
  await act(async () => { await vi.advanceTimersByTimeAsync(6 * 60 * 60 * 1000) })
  expect(ipc.checkForUpdates).toHaveBeenCalledTimes(1)
  await act(async () => { hook.result.current.toggle(false) })
  await act(async () => { done({ ...idle, readyVersion: '9.9.9' }) })
  expect(hook.result.current.status?.readyVersion).toBeNull()
  expect(hook.result.current.status?.enabled).toBe(false)
})
it('shows a prepared notice and installs only after the restart action; errors remain visible in settings', async () => {
  vi.mocked(ipc.checkForUpdates).mockResolvedValue({ ...idle, readyVersion: '9.9.9' })
  vi.mocked(ipc.installPreparedUpdate).mockRejectedValue(new Error('Installer was refused'))
  function View() { const updates = useAppUpdates(); return <><UpdateNotice solid updates={updates} /><UpdateSettings solid updates={updates} /></> }
  render(<View />)
  await act(async () => {})
  expect(screen.getByText(/新版本已准备好/)).toBeVisible()
  expect(ipc.installPreparedUpdate).not.toHaveBeenCalled()
  await act(async () => { fireEvent.click(screen.getByRole('button', { name: '重启更新' })) })
  expect(ipc.installPreparedUpdate).toHaveBeenCalledTimes(1)
  expect(screen.getByRole('alert')).toHaveTextContent('Installer was refused')
})
