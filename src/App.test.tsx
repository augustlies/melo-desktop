import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import App from './App'

describe('home player shell', () => {
  it('renders the Chinese home and pinned listening shortcuts', () => {
    render(<App />)
    expect(screen.getByRole('heading', { name: /让音乐，慢下来/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /晚风收藏/ })).toBeInTheDocument()
    expect(screen.getByText('常听常新')).toBeInTheDocument()
  })

  it('toggles playback and likes the current track', () => {
    render(<App />)
    fireEvent.click(screen.getAllByRole('button', { name: '暂停' })[0])
    expect(screen.getAllByRole('button', { name: '播放' })).toHaveLength(1)
    const likeButtons = screen.getAllByRole('button', { name: '喜欢当前歌曲' })
    fireEvent.click(likeButtons[1])
    expect(likeButtons[1]).toHaveClass('liked')
  })
})
