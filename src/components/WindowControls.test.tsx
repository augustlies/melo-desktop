import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { controlWindow, prepareWindowDecoration } from '../lib/ipc'
import { WindowControls } from './WindowControls'

vi.mock('../lib/ipc', () => ({ isDesktop: () => true, controlWindow: vi.fn(), prepareWindowDecoration: vi.fn() }))

describe('native window controls', () => {
  beforeEach(() => { vi.mocked(controlWindow).mockReset(); vi.mocked(prepareWindowDecoration).mockResolvedValue('existing') })

  it('dispatches minimize, maximize and close through the IPC boundary', () => {
    render(<WindowControls />)
    fireEvent.click(screen.getByRole('button', { name: '最小化窗口' }))
    fireEvent.click(screen.getByRole('button', { name: '切换窗口最大化' }))
    fireEvent.click(screen.getByRole('button', { name: '关闭窗口' }))
    expect(vi.mocked(controlWindow).mock.calls).toEqual([['minimize'], ['toggleMaximize'], ['close']])
  })

  it('reports native failures and clears them on retry', async () => {
    vi.mocked(controlWindow).mockRejectedValueOnce(new Error('permission denied'))
    render(<WindowControls />)
    fireEvent.click(screen.getByRole('button', { name: '最小化窗口' }))
    expect(await screen.findByRole('status')).toHaveTextContent('窗口操作失败')
    fireEvent.click(screen.getByRole('button', { name: '最小化窗口' }))
    await waitFor(() => expect(screen.queryByRole('status')).not.toBeInTheDocument())
  })

  it('ignores a late error from an older operation', async () => {
    let rejectOld!: (reason: Error) => void
    vi.mocked(controlWindow).mockImplementationOnce(() => new Promise((_, reject) => { rejectOld = reject }))
    render(<WindowControls />)
    fireEvent.click(screen.getByRole('button', { name: '最小化窗口' }))
    fireEvent.click(screen.getByRole('button', { name: '切换窗口最大化' }))
    rejectOld(new Error('old error'))
    await waitFor(() => expect(controlWindow).toHaveBeenCalledTimes(2))
    expect(screen.queryByRole('status')).not.toBeInTheDocument()
  })
})

it('replaces duplicate React buttons with measured native controls after successful Windows activation', async () => {
  vi.mocked(prepareWindowDecoration).mockResolvedValue('custom')
  const { container } = render(<WindowControls />)
  await waitFor(() => expect(screen.queryByRole('button', { name: '切换窗口最大化' })).not.toBeInTheDocument())
  expect(container.querySelector('.native-window-clearance')).toBeInTheDocument()
})
