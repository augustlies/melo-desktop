import { expect, test } from '@playwright/test'

test('OS Pause overtaking a gapless event is applied to the adopted track (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>()
    const listeners = new Map<string, number>()
    let callbackId = 0, loadId = 0
    let staged: { id: number; afterId: number; trackId: string } | null = null
    const calls: string[] = []
    const queue = ['把光留在此刻', '下一首也陪着我', '窗外的风'].map((title, i) => ({
      key: `track-${i}`, libraryId: `track-${i}`, title, artist: 'Melo Originals', art: ['art-ocean', 'art-flower', 'art-city'][i], durationMs: 45000,
    }))
    localStorage.setItem('melo-playback-memory', JSON.stringify({ version: 1, current: queue[0], queue, positionMs: 0 }))
    const emit = (event: string, payload: unknown) => callbacks.get(listeners.get(event)!)?.({ event, payload })
    const player = (type: string, payload: unknown) => emit('player:event', { requestId: loadId, type, payload })
    Object.assign(globalThis, { __transitionFixture: {
      calls, staged: () => staged,
      earlyPause: () => emit('media:control', { loadId: staged!.id, action: 'pause', positionMs: null }),
      transition: () => {
        const next = staged!
        loadId = next.id
        player('transition', { fromRequestId: next.afterId, trackId: next.trackId, origin: 'playlist', path: '/synthetic/next.wav' })
        player('ready', { durationMs: 45000 }); player('playing', true)
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (event: unknown) => void) => { callbacks.set(++callbackId, callback); return callbackId },
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push(command)
        if (command === 'plugin:event|listen') { listeners.set(String(args.event), Number(args.handler)); return args.handler }
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'library_resolve') return { requestId: args.requestId, data: { sourceId: 7, path: '/synthetic/original.wav' } }
        if (command === 'player_load') { loadId = Number(args.requestId); setTimeout(() => player('ready', { durationMs: 45000 }), 0) }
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
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as Fixture).__transitionFixture.staged()?.trackId)).toBe('track-1')
  const transport = await page.getByRole('slider', { name: '播放进度' }).elementHandle()
  await page.evaluate(() => (globalThis as unknown as Fixture).__transitionFixture.earlyPause())
  expect(await page.evaluate(() => (globalThis as unknown as Fixture).__transitionFixture.calls.filter(c => c === 'player_pause').length)).toBe(0)
  await page.evaluate(() => (globalThis as unknown as Fixture).__transitionFixture.transition())
  await expect(page.locator('.now-copy strong')).toHaveText('下一首也陪着我')
  await expect(page.getByRole('button', { name: '播放', exact: true })).toBeVisible()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as Fixture).__transitionFixture.staged()?.trackId)).toBe('track-2')
  expect(await transport?.evaluate(element => element.isConnected)).toBe(true)
  const calls = await page.evaluate(() => (globalThis as unknown as Fixture).__transitionFixture.calls)
  for (const command of ['player_load', 'player_play', 'player_stop', 'player_pause']) expect(calls.filter(c => c === command)).toHaveLength(1)
  await page.getByRole('button', { name: '播放队列', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '接下来播放' })
  await dialog.getByLabel('单曲循环').click()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as Fixture).__transitionFixture.staged()?.trackId)).toBe('track-1')
  await expect(page.locator('.now-copy strong')).toHaveText('下一首也陪着我')
  await dialog.getByLabel('顺序播放').click()
  await expect(dialog.getByLabel('顺序播放')).toBeChecked()
  await page.screenshot({ path: 'docs/screenshots/v2-transition.png', animations: 'disabled' })
})

type Fixture = { __transitionFixture: { calls: string[]; staged: () => { trackId: string } | null; earlyPause: () => void; transition: () => void } }
