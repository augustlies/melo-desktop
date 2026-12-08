import { expect, test } from '@playwright/test'

test('queue playback mode persists without changing transport and explicit Next still advances', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '播放队列', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '接下来播放' })
  const timeline = page.getByRole('slider', { name: '播放进度' })
  await timeline.evaluate(element => element.setAttribute('data-playback-mode-transport', 'same'))
  await dialog.getByLabel('单曲循环').click()
  await expect(dialog.getByLabel('单曲循环')).toBeChecked()
  await expect(page.locator('.queue-button')).toHaveAttribute('data-playback-mode', 'repeat-one')
  await expect(timeline).toHaveAttribute('data-playback-mode-transport', 'same')
  await page.screenshot({ path: 'docs/screenshots/v2-playback-mode.png', animations: 'disabled' })
  await page.reload()
  await page.getByRole('button', { name: '播放队列', exact: true }).click()
  await expect(page.getByRole('dialog', { name: '接下来播放' }).getByLabel('单曲循环')).toBeChecked()
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: '下一首', exact: true }).click()
  await expect(page.locator('.now-copy strong')).toHaveText('Sweet Disposition')
})

test('native completion, repeat speculation and stale transitions follow the latest mode (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>()
    const listeners = new Map<string, number>()
    let callbackId = 0, loadId = 0
    let staged: { id: number; afterId: number; trackId: string } | null = null
    const loads: string[] = [], calls: string[] = []
    const queue = ['First light', 'Last light'].map((title, index) => ({ key: `mode-${index}`, libraryId: `mode-${index}`, title, artist: 'Melo Originals', art: 'art-flower', durationMs: 10000 }))
    if (!localStorage.getItem('melo-playback-memory')) localStorage.setItem('melo-playback-memory', JSON.stringify({ version: 1, current: queue[1], queue, positionMs: 4000 }))
    const emit = (event: string, payload: unknown) => callbacks.get(listeners.get(event)!)?.({ event, payload })
    const player = (type: string, payload?: unknown, id = loadId) => emit('player:event', { requestId: id, type, payload })
    Object.assign(globalThis, { __modeFixture: {
      calls, loads, staged: () => staged,
      complete: () => player('finished'),
      transition: (next: { id: number; afterId: number; trackId: string }) => {
        player('transition', { fromRequestId: next.afterId, trackId: next.trackId, origin: 'playlist', path: '/synthetic/next.wav' }, next.id)
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (event: unknown) => void) => { callbacks.set(++callbackId, callback); return callbackId },
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push(command)
        if (command === 'plugin:event|listen') { listeners.set(String(args.event), Number(args.handler)); return args.handler }
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'library_resolve') return { requestId: args.requestId, data: { sourceId: 7, path: '/synthetic/track.wav' } }
        if (command === 'player_load') {
          loadId = Number(args.requestId); loads.push((args.context as { trackId: string }).trackId)
          setTimeout(() => player('ready', { durationMs: 10000 }), 0)
        }
        if (command === 'player_clear_next') staged = null
        if (command === 'player_queue_next') staged = { id: Number(args.requestId), afterId: Number(args.afterId), trackId: (args.context as { trackId: string }).trackId }
        if (command === 'player_play') player('playing', true)
        if (command === 'player_pause') player('playing', false)
        return { requestId: args.requestId, accepted: true, error: null }
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '播放', exact: true }).click()
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toBeVisible()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.staged())).toBeNull()
  const timeline = await page.getByRole('slider', { name: '播放进度' }).elementHandle()
  await page.getByRole('button', { name: '暂停', exact: true }).click()
  const before = await page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.calls.filter(call => ['player_load', 'player_seek', 'player_play', 'player_pause', 'player_stop'].includes(call)))
  await page.getByRole('button', { name: '播放队列', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '接下来播放' })
  await dialog.getByLabel('列表循环').click()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.staged()?.trackId)).toBe('mode-0')
  const stale = await page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.staged()!)
  await dialog.getByLabel('单曲循环').click()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.staged()?.trackId)).toBe('mode-1')
  await page.evaluate(next => (globalThis as unknown as ModeFixture).__modeFixture.transition(next), stale)
  await expect(page.locator('.now-copy strong')).toHaveText('Last light')
  const after = await page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.calls.filter(call => ['player_load', 'player_seek', 'player_play', 'player_pause', 'player_stop'].includes(call)))
  expect(after).toEqual(before)
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: '播放', exact: true }).click()
  await page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.complete())
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.loads)).toEqual(['mode-1', 'mode-1'])
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toBeVisible()
  await page.getByRole('button', { name: '播放队列', exact: true }).click()
  await dialog.getByLabel('顺序播放').click()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.staged())).toBeNull()
  await page.keyboard.press('Escape')
  await page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.complete())
  await expect(page.getByRole('button', { name: '播放', exact: true })).toBeVisible()
  expect(await page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.loads)).toEqual(['mode-1', 'mode-1'])
  await page.getByRole('button', { name: '播放', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as ModeFixture).__modeFixture.loads)).toEqual(['mode-1', 'mode-1', 'mode-1'])
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toBeVisible()
  expect(await timeline?.evaluate(element => element.isConnected)).toBe(true)
})

test('English playback modes fit compact light solid with keyboard selection', async ({ page }) => {
  await page.addInitScript(() => { localStorage.setItem('melo-language', 'en'); localStorage.setItem('melo.colorTheme', 'light') })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.setViewportSize({ width: 900, height: 600 })
  await page.goto('/')
  await page.getByRole('button', { name: 'Play queue', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Up next' })
  await dialog.getByLabel('In order').focus()
  await page.keyboard.press('ArrowRight')
  await expect(dialog.getByLabel('Repeat queue')).toBeChecked()
  await page.keyboard.press('ArrowRight')
  await expect(dialog.getByLabel('Repeat one')).toBeChecked()
  expect(await dialog.evaluate(element => element.scrollWidth <= element.clientWidth && element.getBoundingClientRect().bottom <= innerHeight)).toBe(true)
  await page.screenshot({ path: 'docs/screenshots/v2-playback-mode-light-solid.png', animations: 'disabled' })
})

type ModeFixture = { __modeFixture: { calls: string[]; loads: string[]; staged: () => { id: number; afterId: number; trackId: string } | null; complete: () => void; transition: (next: { id: number; afterId: number; trackId: string }) => void } }
