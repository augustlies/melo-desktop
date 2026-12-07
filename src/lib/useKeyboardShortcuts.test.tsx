import { act, fireEvent, render, renderHook } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { useKeyboardShortcuts, type ShortcutActions } from './useKeyboardShortcuts'

function actions(): ShortcutActions {
  return { toggle: vi.fn(), back: vi.fn(), forward: vi.fn(), previous: vi.fn(), next: vi.fn(), quieter: vi.fn(), louder: vi.fn(), mute: vi.fn(), search: vi.fn(), lyrics: vi.fn(), queue: vi.fn(), help: vi.fn() }
}
const key = (value: string, options: KeyboardEventInit = {}, target: EventTarget = window) => {
  const event = new KeyboardEvent('keydown', { key: value, bubbles: true, cancelable: true, composed: true, ...options })
  act(() => { target.dispatchEvent(event) })
  return event
}

describe('focused player keyboard shortcuts', () => {
  it('maps keys, reserves modifiers and repeats only seek/volume', () => {
    const commands = actions(); renderHook(() => useKeyboardShortcuts(commands))
    expect(key(' ').defaultPrevented).toBe(true)
    key(' ', { repeat: true }); key('m'); key('l'); key('q'); key('?', { shiftKey: true })
    key('ArrowLeft'); key('ArrowLeft', { repeat: true }); key('ArrowRight')
    key('ArrowDown'); key('ArrowUp', { repeat: true })
    key('ArrowLeft', { ctrlKey: true }); key('ArrowRight', { metaKey: true })
    key('ArrowRight', { ctrlKey: true, repeat: true })
    key('k', { ctrlKey: true }); key('k', { metaKey: true })
    expect(commands.toggle).toHaveBeenCalledOnce()
    expect(commands.back).toHaveBeenCalledTimes(2)
    for (const action of ['forward', 'previous', 'next', 'quieter', 'louder', 'mute', 'lyrics', 'queue', 'help'] as const) expect(commands[action]).toHaveBeenCalledOnce()
    expect(commands.search).toHaveBeenCalledTimes(2)
    for (const options of [{ altKey: true }, { ctrlKey: true }, { shiftKey: true }, { metaKey: true }, { ctrlKey: true, metaKey: true }]) expect(key(' ', options).defaultPrevented).toBe(false)
    expect(key('s').defaultPrevented).toBe(false)
  })

  it('preserves input, contenteditable, shadow controls, IME and handled events', () => {
    const commands = actions(); renderHook(() => useKeyboardShortcuts(commands))
    const view = render(<div><input /><textarea /><select /><button><span>Button</span></button><a href="#">Link</a><div contentEditable><span>Editor</span></div><div role="slider" /><div role="button" /></div>)
    for (const el of view.container.querySelectorAll('input,textarea,select,button span,a,[contenteditable] span,[role]')) expect(key(' ', {}, el).defaultPrevented).toBe(false)
    const shadowHost = document.createElement('div'); document.body.append(shadowHost)
    const input = document.createElement('input'); shadowHost.attachShadow({ mode: 'open' }).append(input)
    key(' ', {}, input); shadowHost.remove()
    key(' ', { isComposing: true }); key(' ', { keyCode: 229 })
    const prevent = (event: Event) => event.preventDefault()
    document.body.addEventListener('keydown', prevent)
    key(' ', {}, document.body)
    document.body.removeEventListener('keydown', prevent)
    expect(commands.toggle).not.toHaveBeenCalled()
  })

  it('blocks all shortcuts during dialogs even if focus escapes, then resumes and cleans up', () => {
    const commands = actions(); const view = renderHook(() => useKeyboardShortcuts(commands))
    const dialog = document.createElement('dialog'); document.body.append(dialog); dialog.showModal()
    expect(key('ArrowRight').defaultPrevented).toBe(false)
    key('k', { ctrlKey: true }); expect(commands.search).not.toHaveBeenCalled()
    dialog.close(); dialog.remove()
    key('ArrowRight'); expect(commands.forward).toHaveBeenCalledOnce()
    view.unmount(); key('ArrowRight'); expect(commands.forward).toHaveBeenCalledOnce()
  })

  it('uses fresh callbacks and remembers opt-out across remounts without disabling controls', () => {
    const first = actions(), second = actions()
    const view = renderHook(({ commands }) => useKeyboardShortcuts(commands), { initialProps: { commands: first } })
    view.rerender({ commands: second }); key('m')
    expect(first.mute).not.toHaveBeenCalled(); expect(second.mute).toHaveBeenCalledOnce()
    act(() => view.result.current.change(false))
    expect(key(' ').defaultPrevented).toBe(false)
    view.unmount()
    const restored = renderHook(() => useKeyboardShortcuts(second))
    expect(restored.result.current.enabled).toBe(false)
    act(() => restored.result.current.change(true)); key(' ')
    expect(second.toggle).toHaveBeenCalledOnce()
    const click = vi.fn(); const button = render(<button onClick={click}>Play</button>)
    fireEvent.click(button.getByText('Play')); expect(click).toHaveBeenCalledOnce()
  })
})
