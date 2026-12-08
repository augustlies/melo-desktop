import { expect, test } from '@playwright/test'

test('background matching stop waits for worker completion, then permits retry without playback (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>()
    let callbackId = 0, listener = 0, requestId = 0, starts = 0, stops = 0
    const playback: string[] = []
    const emit = (running: boolean, id = requestId) => callbacks.get(listener)?.({ event: 'library:match', payload: { requestId: id, completed: 0, total: 2, running } })
    Object.assign(globalThis, { __matchFixture: { playback, finish: () => emit(false), stale: () => emit(false, requestId - 1), counts: () => ({ starts, stops }) } })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (event: unknown) => void) => { callbacks.set(++callbackId, callback); return callbackId },
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (/^player_(load|load_url|play|pause|seek|stop|queue_next)$/.test(command) || /^(library_resolve|ytdlp_resolve|ytdlp_resolve_audio)$/.test(command)) playback.push(command)
        if (command === 'plugin:event|listen') { if (args.event === 'library:match') listener = Number(args.handler); return args.handler }
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'library_read') return { requestId: args.requestId, data: { playlists: [], tracks: [
          { id: 'one', title: '窗边的风', artist: 'Melo Originals', album: 'At Home', durationMs: 180000, loved: true, matchStatus: 'unmatched' },
          { id: 'two', title: 'After the Rain', artist: 'Melo Originals', album: 'At Home', durationMs: 200000, loved: false, matchStatus: 'unmatched' },
        ] } }
        if (command === 'library_match_start') { requestId = Number(args.requestId); starts++; emit(true); return { requestId, data: null } }
        if (command === 'library_match_cancel') { stops++; return null }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await expect(page.getByRole('group', { name: '窗边的风 - Melo Originals' })).toBeVisible()
  const transport = await page.getByRole('slider', { name: '播放进度' }).elementHandle()
  const start = page.getByRole('button', { name: '后台补齐音源', exact: true })
  await start.click()
  await expect(start).toBeDisabled()
  await page.getByRole('button', { name: '停止补齐', exact: true }).click()
  await expect(start).toBeDisabled() // Cancellation acknowledgement alone never releases the worker.
  await page.evaluate(() => (globalThis as unknown as Fixture).__matchFixture.finish())
  await expect(start).toBeEnabled()
  await expect(page.getByText(/本次补齐已结束 · 0 \/ 2/)).toBeVisible()
  await page.screenshot({ path: 'docs/screenshots/v2-match-cancel.png', animations: 'disabled' })
  await start.click()
  await page.evaluate(() => (globalThis as unknown as Fixture).__matchFixture.stale())
  await expect(start).toBeDisabled()
  await page.getByRole('button', { name: '停止补齐', exact: true }).click()
  await page.evaluate(() => (globalThis as unknown as Fixture).__matchFixture.finish())
  await expect(start).toBeEnabled()
  await page.getByRole('button', { name: 'Language / 语言' }).click()
  await expect(page.getByRole('button', { name: 'Match sources in background' })).toBeEnabled()
  expect(await transport?.evaluate(element => element.isConnected)).toBe(true)
  const evidence = await page.evaluate(() => {
    const fixture = (globalThis as unknown as Fixture).__matchFixture
    return { ...fixture.counts(), playback: fixture.playback }
  })
  expect(evidence).toEqual({ starts: 2, stops: 2, playback: [] })
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
})

type Fixture = { __matchFixture: { playback: string[]; finish: () => void; stale: () => void; counts: () => { starts: number; stops: number } } }
