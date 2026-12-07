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
    fireEvent.click(screen.getByRole('button', { name: '暂停' }))
    expect(screen.getByRole('button', { name: '播放' })).toBeInTheDocument()
    const likeButton = screen.getByRole('button', { name: '喜欢当前歌曲' })
    fireEvent.click(likeButton)
    expect(likeButton).toHaveClass('liked')
  })

  it('persists solid mode and keeps playback controls available without glisse effects', () => {
    const view = render(<App />)
    fireEvent.click(screen.getByRole('button', { name: '纯色模式' }))
    expect(document.documentElement).toHaveAttribute('data-perf', 'low')
    expect(screen.getByRole('button', { name: '暂停' })).toHaveClass('solid-play-button')
    fireEvent.click(screen.getByRole('button', { name: '暂停' }))
    expect(screen.getByRole('button', { name: '播放' })).toBeInTheDocument()
    view.unmount()
    render(<App />)
    expect(screen.getByRole('button', { name: '纯色模式' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('expands and collapses Now Playing without replacing transport or losing paused position', () => {
    render(<App />)
    fireEvent.click(screen.getByRole('button', { name: '暂停' }))
    const timeline = screen.getByRole('slider', { name: '播放进度' })
    const expand = screen.getByRole('button', { name: '展开正在播放' })
    fireEvent.click(expand)
    expect(screen.getByRole('button', { name: '收起正在播放' })).toHaveFocus()
    expect(screen.getByRole('heading', { name: 'Sunset Lover' })).toBeVisible()
    expect(screen.getByRole('slider', { name: '播放进度' })).toBe(timeline)
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.getByRole('heading', { name: /让音乐，慢下来/ })).toBeVisible()
    expect(screen.getByRole('button', { name: /^播放$/ })).toBeVisible()
    expect(screen.getByRole('slider', { name: '播放进度' })).toBe(timeline)
  })

  it('disables native window controls in browser preview', () => {
    render(<App />)
    expect(screen.getByRole('button', { name: '关闭窗口' })).toBeDisabled()
  })
})
