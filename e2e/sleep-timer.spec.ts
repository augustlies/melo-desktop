import { expect, test } from '@playwright/test'

test('sleep timer presets, replacement, cancel, expiry and explicit resume (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>(); let id = 0, listener = 0, revision = 0, loadId = 0
    const calls: { command: string; args: Record<string, unknown> }[] = []
    const emit = (type: string, payload: unknown) => callbacks.get(listener)?.({ event: 'player:event', payload: { requestId: loadId, type, payload } })
    Object.defineProperty(globalThis, '__sleepTest', { value: { calls, expire: () => { emit('sleepTimer', { revision: ++revision, remainingMs: null, expired: true }); emit('playing', false) } } })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (event: unknown) => void) => { callbacks.set(++id, callback); return id },
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push({ command, args })
        if (command === 'plugin:event|listen') { if (args.event === 'player:event') listener = Number(args.handler); return id }
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'library_resolve') return { requestId: args.requestId, data: { sourceId: 7, path: '/synthetic/sleep.wav' } }
        if (command === 'player_load') { loadId = Number(args.requestId); setTimeout(() => emit('ready', { durationMs: 45000 }), 0) }
        if (command === 'player_play') emit('playing', true)
        if (command === 'player_sleep_timer') emit('sleepTimer', { revision: args.query ? revision : ++revision, remainingMs: args.minutes == null ? null : Number(args.minutes) * 60000, expired: false })
        return { requestId: args.requestId, accepted: true, error: null }
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
    const current = { key: 'original', libraryId: 'original', title: '把夜晚交给音乐', artist: 'Melo Studio', art: 'art-ocean', durationMs: 45000 }
    if (!localStorage.getItem('melo-playback-memory')) localStorage.setItem('melo-playback-memory', JSON.stringify({ version: 1, current, queue: [current], positionMs: 0 }))
  })
  await page.goto('/')
  await page.getByRole('button', { name: '播放', exact: true }).click()
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toBeVisible()
  await page.getByRole('button', { name: '音频设置', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '音频设置' })
  const panel = dialog.getByRole('region', { name: '睡眠定时' })
  await panel.getByRole('button', { name: '30 分钟', exact: true }).click()
  await expect(panel.getByRole('status')).toContainText('29:')
  await expect(page.getByRole('button', { name: '音频设置', exact: true })).toHaveClass(/sleep-timer-active/)
  await page.screenshot({ path: 'docs/screenshots/v2-sleep-timer-dark.png', animations: 'disabled' })
  await panel.getByRole('spinbutton', { name: '自定分钟' }).fill('1')
  await panel.getByRole('button', { name: '开始定时' }).click()
  await expect(panel.getByRole('status')).toContainText('0:')
  await panel.getByRole('button', { name: '取消定时' }).click()
  await expect(panel.getByRole('status')).toHaveText('未开启')
  await panel.getByRole('button', { name: '15 分钟', exact: true }).click()
  await page.evaluate(() => (globalThis as unknown as { __sleepTest: { expire: () => void } }).__sleepTest.expire())
  await expect(panel.getByRole('status')).toHaveText('已到时间，音乐已暂停')
  await page.keyboard.press('Escape')
  await expect(dialog).not.toBeVisible()
  await page.getByRole('button', { name: '播放', exact: true }).click()
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toBeVisible()
  const plays = await page.evaluate(() => (globalThis as unknown as { __sleepTest: { calls: { command: string; args: Record<string, unknown> }[] } }).__sleepTest.calls.filter(c => c.command === 'player_play'))
  expect(plays.map(c => c.args.sleepRevision)).toEqual([0, 5])
  await page.reload()
  await page.getByRole('button', { name: '音频设置', exact: true }).click()
  await expect(panel.getByRole('status')).toHaveText('未开启')
})

test('sleep controls fit light solid English at minimum window size with reduced motion', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '外观设置' }).click()
  await page.getByRole('button', { name: '浅色', exact: true }).click()
  await page.getByRole('button', { name: '就这样听', exact: true }).click()
  await page.getByRole('button', { name: 'Language / 语言' }).click()
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.setViewportSize({ width: 900, height: 600 })
  await page.getByRole('button', { name: 'Audio settings', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Audio settings' })
  await expect(dialog.getByRole('button', { name: 'Start timer' })).toBeDisabled()
  await expect(dialog.getByText('Use the desktop app for the sleep timer.')).toBeVisible()
  await dialog.getByRole('button', { name: 'Start timer' }).scrollIntoViewIfNeeded()
  const bounds = await dialog.boundingBox()
  expect(bounds!.y).toBeGreaterThanOrEqual(0)
  expect(bounds!.y + bounds!.height).toBeLessThanOrEqual(600)
  const ranges = await dialog.locator('.sleep-timer button, .sleep-timer input').evaluateAll(elements => elements.map(el => { const rect = el.getBoundingClientRect(); return rect.x >= 0 && rect.right <= 900 }))
  expect(ranges.every(Boolean)).toBe(true)
  await page.screenshot({ path: 'docs/screenshots/v2-sleep-timer-light-solid.png', animations: 'disabled' })
})
