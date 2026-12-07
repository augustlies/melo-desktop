import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { SleepTimer } from './SleepTimer'
import * as ipc from '../lib/ipc'

vi.mock('../lib/ipc', () => ({ isDesktop: () => true, setSleepTimer: vi.fn() }))
const ack = { requestId: 1, accepted: true, error: null }
beforeEach(() => { vi.resetAllMocks(); vi.mocked(ipc.setSleepTimer).mockResolvedValue(ack) })
afterEach(() => vi.useRealTimers())

it('sets presets, validates custom duration, cancels and refreshes only while open', async () => {
  const view = render(<SleepTimer solid open status={null} />)
  fireEvent.click(screen.getByRole('button', { name: '15 分钟' }))
  await waitFor(() => expect(ipc.setSleepTimer).toHaveBeenCalledWith(15))
  const input = screen.getByRole('spinbutton', { name: '自定分钟' })
  for (const value of ['', '0', '181', '1.5']) {
    fireEvent.change(input, { target: { value } })
    expect(screen.getByRole('button', { name: '开始定时' })).toBeDisabled()
  }
  fireEvent.change(input, { target: { value: '1' } })
  fireEvent.click(screen.getByRole('button', { name: '开始定时' }))
  await waitFor(() => expect(ipc.setSleepTimer).toHaveBeenLastCalledWith(1))
  vi.useFakeTimers()
  const status = { revision: 2, remainingMs: 65000, expired: false, at: performance.now() }
  view.rerender(<SleepTimer solid open status={status} />)
  expect(screen.getByRole('status')).toHaveTextContent('1:05')
  act(() => vi.advanceTimersByTime(2000))
  expect(screen.getByRole('status')).toHaveTextContent('1:03')
  fireEvent.click(screen.getByRole('button', { name: '取消定时' }))
  expect(ipc.setSleepTimer).toHaveBeenLastCalledWith(null)
  view.rerender(<SleepTimer solid open={false} status={status} />)
  expect(vi.getTimerCount()).toBe(0)
  view.rerender(<SleepTimer solid open status={{ ...status, remainingMs: null, expired: true }} />)
  expect(screen.getByRole('status')).toHaveTextContent('已到时间，音乐已暂停')
  expect(screen.getByRole('button', { name: '取消定时' })).toBeDisabled()
})

it('ignores stale command errors and unsubscribes on unmount', async () => {
  let reject!: (reason: Error) => void
  vi.mocked(ipc.setSleepTimer).mockImplementationOnce(() => new Promise((_, fail) => { reject = fail }))
  const view = render(<SleepTimer solid open status={null} />)
  fireEvent.click(screen.getByRole('button', { name: '15 分钟' }))
  fireEvent.click(screen.getByRole('button', { name: '30 分钟' }))
  await act(async () => reject(new Error('old operation')))
  expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  vi.mocked(ipc.setSleepTimer).mockResolvedValueOnce({ ...ack, accepted: false, error: 'engine offline' })
  fireEvent.click(screen.getByRole('button', { name: '45 分钟' }))
  await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('engine offline'))
  view.unmount()
})
