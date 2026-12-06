import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { Recommendations } from './Recommendations'
import * as ipc from '../lib/ipc'
vi.mock('../lib/ipc', () => ({ isDesktop: () => true, generateRecommendations: vi.fn(), cancelRecommendations: vi.fn(async () => {}), banRecommendation: vi.fn(), importDjJson: vi.fn(), getDjContext: vi.fn() }))
const item: ipc.RecommendationItem = { track: { id: 'one', title: 'Quiet Hours', artist: 'Melo Studio', album: null, durationMs: 180000, isrc: null, loved: false, matchStatus: 'matched' }, bucket: 'safe', reason: 'From your favorites' }
const response = { requestId: 1, data: { items: [item], notice: '已准备这一组' } }
const props = () => ({ solid: true, currentKey: '', previewTracks: [], onPlay: vi.fn(), onLike: vi.fn(async () => {}), onBan: vi.fn() })
beforeEach(() => { vi.clearAllMocks(); vi.mocked(ipc.generateRecommendations).mockResolvedValue(response) })
describe('recommendation queue', () => {
  it('requires an explicit request, defaults offline and preserves recommendation origin into playback', async () => {
    const callbacks = props(); render(<Recommendations {...callbacks} />)
    expect(ipc.generateRecommendations).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: '为我选一组' }))
    await waitFor(() => expect(screen.getByRole('status')).toHaveTextContent('已准备这一组'))
    expect(ipc.generateRecommendations).toHaveBeenCalledWith(false, false)
    fireEvent.click(screen.getByRole('button', { name: '听这一组' }))
    expect(callbacks.onPlay.mock.calls[0][0]).toMatchObject({ libraryId: 'one', origin: 'rec_safe' })
    fireEvent.click(screen.getByRole('button', { name: /^喜欢$/ }))
    await waitFor(() => expect(screen.getByRole('button', { name: /^喜欢$/ })).toHaveClass('liked'))
    vi.mocked(ipc.banRecommendation).mockResolvedValue({ requestId: 2, data: null })
    fireEvent.click(screen.getByRole('button', { name: '不再推荐 Quiet Hours' }))
    await waitFor(() => expect(screen.queryByRole('group', { name: 'Quiet Hours - Melo Studio' })).not.toBeInTheDocument())
    expect(callbacks.onBan).toHaveBeenCalledOnce()
  })
  it('cancellation discards a late queue and releases the active operation on unmount', async () => {
    let complete!: (value: typeof response) => void
    vi.mocked(ipc.generateRecommendations).mockImplementation(() => new Promise(resolve => { complete = resolve }))
    const view = render(<Recommendations {...props()} />)
    fireEvent.click(screen.getByRole('button', { name: '为我选一组' }))
    fireEvent.click(screen.getByRole('button', { name: '取消' }))
    await act(async () => complete(response))
    expect(screen.queryByText('Quiet Hours')).not.toBeInTheDocument()
    expect(ipc.cancelRecommendations).toHaveBeenCalledOnce()
    fireEvent.click(screen.getByRole('button', { name: '为我选一组' })); view.unmount()
    expect(ipc.cancelRecommendations).toHaveBeenCalledTimes(2)
  })
  it('surfaces shortages and sanitised service failures without starting playback', async () => {
    vi.mocked(ipc.generateRecommendations).mockResolvedValue({ requestId: 3, data: { items: [], notice: '候选不足，冷却继续生效' } })
    const callbacks = props(); render(<Recommendations {...callbacks} />)
    fireEvent.click(screen.getByRole('button', { name: '为我选一组' }))
    await waitFor(() => expect(screen.getByRole('status')).toHaveTextContent('候选不足'))
    expect(callbacks.onPlay).not.toHaveBeenCalled()
    vi.mocked(ipc.generateRecommendations).mockRejectedValue(new Error('请检查 Token'))
    fireEvent.click(screen.getByRole('button', { name: '换一组' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('请检查 Token')
  })
})
