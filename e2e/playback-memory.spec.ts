import { expect, test } from '@playwright/test'

test('reload restores queue/position paused, resolves only on play, and seeks before native Play (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>(); let id = 0, listener = 0, loadId = 0
    const calls: { command: string; args: Record<string, unknown> }[] = []
    const emit = (type: string, payload: unknown) => callbacks.get(listener)?.({ event: 'player:event', payload: { requestId: loadId, type, payload } })
    Object.defineProperty(globalThis, '__memoryTest', { value: { calls, emit } })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (event: unknown) => void) => { callbacks.set(++id, callback); return id },
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push({ command, args })
        if (command === 'plugin:event|listen') { if (args.event === 'player:event') listener = Number(args.handler); return id }
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'library_resolve') return { requestId: args.requestId, data: { sourceId: 7, path: '/synthetic/pick-up.wav' } }
        if (command === 'player_load') { loadId = Number(args.requestId); setTimeout(() => emit('ready', { durationMs: 45000 }), 0) }
        if (command === 'player_seek') emit('positionMs', args.positionMs)
        if (command === 'player_play') emit('playing', true)
        if (command === 'player_pause') emit('playing', false)
        return { requestId: args.requestId, accepted: true, error: null }
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.evaluate(() => {
    const current = { key: 'original', libraryId: 'original', title: '把光留在此刻', artist: 'Melo Studio', art: 'art-ocean', durationMs: 45000 }
    localStorage.setItem('melo-playback-memory', JSON.stringify({ version: 1, current, queue: [current, { ...current, key: 'next', libraryId: 'next', title: '下一首也陪着我', art: 'art-flower' }], positionMs: 12345 }))
  })
  await page.reload()
  const calls = () => page.evaluate(() => (globalThis as unknown as { __memoryTest: { calls: { command: string; args: Record<string, unknown> }[] } }).__memoryTest.calls)
  await expect(page.locator('.now-copy strong')).toHaveText('把光留在此刻')
  await expect(page.getByText('已恢复，点击播放继续', { exact: true })).toBeVisible()
  await expect(page.getByRole('slider', { name: '播放进度' })).toHaveValue('12345')
  await expect(page.getByRole('button', { name: '播放', exact: true })).toBeEnabled()
  expect((await calls()).filter(c => ['library_resolve', 'player_load', 'player_seek', 'player_play', 'player_queue_next', 'ytdlp_search'].includes(c.command))).toHaveLength(0)
  await page.screenshot({ path: 'docs/screenshots/v2-memory-restored.png', animations: 'disabled' })
  await page.getByRole('slider', { name: '播放进度' }).fill('18000')
  expect((await calls()).some(c => c.command === 'player_seek')).toBe(false)
  await page.getByRole('button', { name: '播放', exact: true }).click()
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toBeVisible()
  const sent = await calls()
  expect(sent.find(c => c.command === 'library_resolve')?.args.id).toBe('original')
  expect(sent.find(c => c.command === 'player_seek')?.args.positionMs).toBe(18000)
  expect(sent.findIndex(c => c.command === 'player_seek')).toBeLessThan(sent.findIndex(c => c.command === 'player_play'))
  await page.getByRole('button', { name: '暂停', exact: true }).click()
  await expect(page.getByRole('button', { name: '播放', exact: true })).toBeVisible()
  await page.reload()
  await expect(page.getByText('已恢复，点击播放继续', { exact: true })).toBeVisible()
  await expect.poll(() => page.getByRole('slider', { name: '播放进度' }).inputValue().then(Number)).toBeGreaterThanOrEqual(18000)
  await page.getByRole('button', { name: '播放队列', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '接下来播放' })
  await expect(dialog.locator('.queue-track strong')).toHaveText(['把光留在此刻', '下一首也陪着我'])
  await expect(dialog.getByRole('checkbox', { name: /记住播放进度与队列/ })).toBeChecked()
  await page.screenshot({ path: 'docs/screenshots/v2-memory-queue.png', animations: 'disabled' })
  await page.keyboard.press('Escape')
  await expect(dialog).not.toBeVisible()
  await page.getByRole('button', { name: '下一首', exact: true }).click()
  await expect(page.locator('.now-copy strong')).toHaveText('下一首也陪着我')
  await expect.poll(async () => (await calls()).find(c => c.command === 'library_resolve')?.args.id).toBe('next')
  expect((await calls()).filter(c => c.command === 'player_seek')).toHaveLength(0)
})

test('memory opt-out clears saved state and persists in English, light/solid and reduced motion', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '下一首', exact: true }).click()
  await expect.poll(() => page.evaluate(() => localStorage.getItem('melo-playback-memory'))).not.toBeNull()
  await page.getByRole('button', { name: '外观设置' }).click()
  await page.getByRole('button', { name: '浅色', exact: true }).click()
  await page.getByRole('button', { name: '就这样听', exact: true }).click()
  await expect(page.getByRole('dialog')).not.toBeVisible()
  await page.getByRole('button', { name: 'Language / 语言' }).click()
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  await page.setViewportSize({ width: 900, height: 600 })
  await page.getByRole('button', { name: 'Play queue', exact: true }).click()
  const checkbox = page.getByRole('checkbox', { name: /Remember progress and queue/ })
  await expect(checkbox).toBeChecked()
  await checkbox.uncheck()
  await expect.poll(() => page.evaluate(() => localStorage.getItem('melo-playback-memory'))).toBeNull()
  const bounds = await page.getByRole('dialog', { name: 'Up next' }).boundingBox()
  expect(bounds).not.toBeNull()
  expect(Math.abs(bounds!.x + bounds!.width / 2 - 450)).toBeLessThan(2)
  expect(Math.abs(bounds!.y + bounds!.height / 2 - 300)).toBeLessThan(2)
  await page.screenshot({ path: 'docs/screenshots/v2-memory-light-solid.png', animations: 'disabled' })
  await page.reload()
  await page.getByRole('button', { name: 'Play queue', exact: true }).click()
  await expect(checkbox).not.toBeChecked()
  expect(await page.evaluate(() => localStorage.getItem('melo-playback-memory'))).toBeNull()
})
