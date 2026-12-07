import { act, renderHook } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'
import { onNativeFileDrop, type NativeFileDrop } from './ipc'
import { useNativeFileDrop } from './useNativeFileDrop'

vi.mock('./ipc', () => ({ onNativeFileDrop: vi.fn() }))
let emit: (event: NativeFileDrop) => void
beforeEach(() => { vi.mocked(onNativeFileDrop).mockImplementation(async callback => { emit = callback; return vi.fn<() => void>() }) })

it('tracks native enter/leave, ignores modal/empty drops and uses the latest callback', async () => {
  const first = vi.fn(), next = vi.fn(), error = vi.fn()
  const view = renderHook(({ onDrop, blocked }) => useNativeFileDrop(onDrop, error, blocked), { initialProps: { onDrop: first, blocked: false } })
  await act(async () => emit({ type: 'enter' }))
  expect(view.result.current).toBe(true)
  await act(async () => emit({ type: 'leave' }))
  expect(view.result.current).toBe(false)
  const dialog = document.createElement('dialog'); document.body.append(dialog); dialog.showModal()
  await act(async () => { emit({ type: 'enter' }); emit({ type: 'drop', paths: ['/one.wav'] }) })
  expect(view.result.current).toBe(false)
  expect(first).not.toHaveBeenCalled()
  dialog.close(); dialog.remove()
  view.rerender({ onDrop: next, blocked: true })
  await act(async () => emit({ type: 'drop', paths: ['/one.wav'] }))
  expect(next).not.toHaveBeenCalled()
  view.rerender({ onDrop: next, blocked: false })
  await act(async () => { emit({ type: 'drop', paths: [] }); emit({ type: 'drop', paths: ['/two.wav'] }) })
  expect(next).toHaveBeenCalledExactlyOnceWith(['/two.wav'])
  expect(error).not.toHaveBeenCalled()
})

it('disposes late subscriptions and fences callbacks/errors after unmount', async () => {
  let subscribe!: (stop: () => void) => void
  vi.mocked(onNativeFileDrop).mockImplementation(callback => { emit = callback; return new Promise(resolve => { subscribe = resolve }) })
  const drop = vi.fn(), error = vi.fn(), stop = vi.fn()
  const view = renderHook(() => useNativeFileDrop(drop, error, false))
  view.unmount()
  await act(async () => { emit({ type: 'drop', paths: ['/one.wav'] }); subscribe(stop) })
  expect(stop).toHaveBeenCalledOnce()
  expect(drop).not.toHaveBeenCalled()
  let reject!: (error: string) => void
  vi.mocked(onNativeFileDrop).mockImplementation(() => new Promise((_, fail) => { reject = fail }))
  const other = renderHook(() => useNativeFileDrop(drop, error, false))
  other.unmount()
  await act(async () => reject('late listener failure'))
  expect(error).not.toHaveBeenCalled()
})
