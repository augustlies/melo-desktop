import { useState } from 'react'
import { fireEvent, render, screen } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import { QueueEditor } from './QueueEditor'
import type { PlayableTrack } from '../lib/usePlayer'

const tracks: PlayableTrack[] = ['One', 'Two', 'Three'].map(title => ({ key: title, title, artist: 'Melo', art: 'art-city' }))
function Harness({ onSelect = vi.fn() }: { onSelect?: (track: PlayableTrack) => void }) {
  const [queue, setQueue] = useState(tracks)
  return <QueueEditor tracks={queue} currentKey="One" onChange={setQueue} onSelect={onSelect} />
}
it('reorders with buttons and keyboard while keeping focus, and never starts playback while editing', () => {
  const play = vi.fn()
  render(<Harness onSelect={play} />)
  fireEvent.click(screen.getByRole('button', { name: '上移 Three' }))
  expect(screen.getAllByRole('group').map(row => row.getAttribute('aria-label'))).toEqual(['1. One — Melo', '2. Three — Melo', '3. Two — Melo'])
  expect(screen.getByRole('button', { name: '上移 Three' })).toHaveFocus()
  fireEvent.keyDown(screen.getByRole('button', { name: '播放 Three' }), { altKey: true, key: 'ArrowUp' })
  expect(screen.getByRole('button', { name: '上移 Three' })).toBeDisabled()
  expect(screen.getByRole('button', { name: '播放 Three' })).toHaveFocus()
  expect(play).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('button', { name: '播放 Two' }))
  expect(play).toHaveBeenCalledWith(tracks[1])
})
it('protects current playback, removes other tracks, repairs focus and clears the rest', () => {
  render(<Harness />)
  expect(screen.getByRole('button', { name: '移除 One' })).toBeDisabled()
  fireEvent.click(screen.getByRole('button', { name: '移除 Two' }))
  expect(screen.queryByRole('button', { name: '播放 Two' })).not.toBeInTheDocument()
  expect(screen.getByRole('button', { name: '移除 Three' })).toHaveFocus()
  fireEvent.click(screen.getByRole('button', { name: '清空其余曲目' }))
  expect(screen.getAllByRole('group')).toHaveLength(1)
  expect(screen.getByRole('button', { name: '清空其余曲目' })).toBeDisabled()
  expect(screen.getByRole('button', { name: '播放 One' })).toHaveAttribute('aria-current', 'true')
  expect(screen.getByRole('button', { name: '播放 One' })).toHaveFocus()
})
it('handles an empty queue without inventing a playing track', () => {
  render(<QueueEditor tracks={[]} currentKey="missing" onChange={vi.fn()} onSelect={vi.fn()} />)
  expect(screen.getByText(/队列是空的/)).toBeVisible()
  expect(screen.getByRole('button', { name: '清空其余曲目' })).toBeDisabled()
})
