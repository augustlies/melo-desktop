import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AccountsPage } from './AccountsPage'
import * as ipc from '../lib/ipc'
vi.mock('../lib/ipc', () => ({
  isDesktop: vi.fn(() => true), getCredentialStatus: vi.fn(), onAccountLogin: vi.fn(),
  beginYtmLogin: vi.fn(), cancelAccount: vi.fn(async () => {}), loginSpotify: vi.fn(),
  removeCredential: vi.fn(), storeCredential: vi.fn(), syncSpotify: vi.fn(),
}))
let loginEvent: (event: ipc.AccountLoginEvent) => void
beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(ipc.isDesktop).mockReturnValue(true)
  vi.mocked(ipc.getCredentialStatus).mockResolvedValue({ requestId: 1, configured: [] })
  vi.mocked(ipc.onAccountLogin).mockImplementation(async callback => { loginEvent = callback; return vi.fn<() => void>() })
})
describe('account connections', () => {
  it('clears manual Cookie immediately and stores only through the IPC vault boundary', async () => {
    let complete: (value: ipc.CredentialAck) => void = () => {}
    vi.mocked(ipc.storeCredential).mockImplementation(() => new Promise(resolve => { complete = resolve }))
    render(<AccountsPage solid />)
    await waitFor(() => expect(screen.getByRole('button', { name: '打开登录窗口' })).toBeEnabled())
    const input = screen.getByLabelText('YouTube Music Cookie')
    fireEvent.change(input, { target: { value: 'SID=synthetic-only' } })
    fireEvent.submit(input.closest('form')!)
    expect(input).toHaveValue('')
    expect(ipc.storeCredential).toHaveBeenCalledWith('ytm_cookie', 'SID=synthetic-only')
    expect(screen.queryByText('SID=synthetic-only')).not.toBeInTheDocument()
    await act(async () => complete({ requestId: 2 }))
    expect(await screen.findByRole('status')).toHaveTextContent('Cookie 已加密保存')
  })
  it('ignores stale YTM completion and cancels active login on unmount', async () => {
    vi.mocked(ipc.beginYtmLogin).mockReturnValue({ requestId: 12, result: Promise.resolve({ requestId: 12 }) })
    const view = render(<AccountsPage solid />)
    const start = screen.getByRole('button', { name: '打开登录窗口' })
    await waitFor(() => expect(start).toBeEnabled())
    fireEvent.click(start)
    await act(async () => loginEvent({ requestId: 11, provider: 'ytm', error: null }))
    expect(screen.queryByLabelText('YouTube Music 已连接')).not.toBeInTheDocument()
    expect(start).toBeDisabled()
    view.unmount()
    expect(ipc.cancelAccount).toHaveBeenCalledWith('ytm')
  })
  it('shows a matching login result and surfaces sanitized backend errors', async () => {
    vi.mocked(ipc.beginYtmLogin).mockReturnValue({ requestId: 12, result: Promise.resolve({ requestId: 12 }) })
    render(<AccountsPage solid />)
    const start = screen.getByRole('button', { name: '打开登录窗口' })
    await waitFor(() => expect(start).toBeEnabled())
    fireEvent.click(start)
    await act(async () => loginEvent({ requestId: 12, provider: 'ytm', error: '登录窗口已关闭' }))
    expect(screen.getByRole('alert')).toHaveTextContent('登录窗口已关闭')
    expect(start).toBeEnabled()
    fireEvent.click(start)
    await act(async () => loginEvent({ requestId: 12, provider: 'ytm', error: null }))
    expect(screen.getByLabelText('YouTube Music 已连接')).toBeInTheDocument()
  })
  it('validates BYOK fields, waits for Spotify authorization then syncs saved metadata', async () => {
    vi.mocked(ipc.loginSpotify).mockResolvedValue({ requestId: 3 })
    vi.mocked(ipc.syncSpotify).mockResolvedValue({ requestId: 4, summary: { playlists: 2, tracks: 8 } })
    render(<AccountsPage solid />)
    const login = screen.getByRole('button', { name: '在浏览器授权' })
    await waitFor(() => expect(screen.getByRole('button', { name: '打开登录窗口' })).toBeEnabled())
    expect(login).toBeDisabled()
    fireEvent.change(screen.getByLabelText('Client ID'), { target: { value: 'a'.repeat(32) } })
    fireEvent.change(screen.getByLabelText('本地回调端口'), { target: { value: '80' } })
    expect(login).toBeDisabled()
    fireEvent.change(screen.getByLabelText('本地回调端口'), { target: { value: '43821' } })
    vi.mocked(ipc.getCredentialStatus).mockResolvedValue({ requestId: 3, configured: ['spotify_tokens'] })
    fireEvent.submit(login.closest('form')!)
    expect(await screen.findByLabelText('Spotify 已连接')).toBeInTheDocument()
    expect(ipc.loginSpotify).toHaveBeenCalledWith('a'.repeat(32), 43821)
    const sync = screen.getByRole('button', { name: '同步收藏与本人歌单' })
    await waitFor(() => expect(sync).toBeEnabled())
    fireEvent.click(sync)
    await waitFor(() => expect(screen.getByRole('status')).toHaveTextContent('已同步 2 个歌单、8 个歌单曲目'))
  })
})

it('immediately clears a ListenBrainz token and only sends it into the encrypted vault', async () => {
  vi.mocked(ipc.isDesktop).mockReturnValue(true)
  vi.mocked(ipc.storeCredential).mockResolvedValue({ requestId: 5 })
  render(<AccountsPage solid />)
  const save = screen.getByRole('button', { name: '加密保存 ListenBrainz' })
  await waitFor(() => expect(save).toBeEnabled())
  const token = screen.getByLabelText('ListenBrainz 免费 User Token')
  fireEvent.change(token, { target: { value: 'synthetic-only-token' } })
  fireEvent.submit(save.closest('form')!)
  expect(token).toHaveValue('')
  expect(ipc.storeCredential).toHaveBeenCalledWith('listenbrainz_token', 'synthetic-only-token')
  await waitFor(() => expect(save).toBeEnabled())
})
