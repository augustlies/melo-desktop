import { expect, test } from '@playwright/test'

test('word lyrics use the playback anchor, pause/seek and remain clean in light/solid/reduced motion', async ({ page }) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>(); let callbackId = 0
    let listener = 0, loadId = 0
    const calls: { command: string; args: Record<string, unknown> }[] = []
    const emit = (type: string, payload?: unknown) => callbacks.get(listener)?.({ event: 'player:event', payload: { requestId: loadId, type, payload } })
    Object.defineProperty(globalThis, '__lyricsTest', { value: { calls, emit } })
    const track = { id: 'original', title: '把光留在此刻', artist: 'Melo Studio', album: 'Original acceptance fixtures', durationMs: 45000, loved: false, matchStatus: 'matched' }
    const text = ['把光留在此刻', '让旋律慢慢经过', '窗外的风轻轻说', '下一首也陪着我', '不急着抵达远方', '先听见自己的心跳', '这一刻属于音乐']
    const lyrics = { provider: 'local', format: 'elrc', lines: text.map((line, i) => ({ startMs: i * 5000, endMs: (i + 1) * 5000, text: line, translation: i === 0 ? 'Keep a little light, right here.' : null, words: [...line].map((word, j) => ({ text: word, startMs: i * 5000 + j * 600, endMs: i * 5000 + (j + 1) * 600 })) })) }
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (event: unknown) => void) => { callbacks.set(++callbackId, callback); return callbackId },
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push({ command, args })
        if (command === 'plugin:event|listen') { if (args.event === 'player:event') listener = Number(args.handler); return 1 }
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'metadata_restore_pending') return { requestId: args.requestId, data: null }
        if (command === 'library_read') return { requestId: args.requestId, data: { tracks: [track], playlists: [] } }
        if (command === 'library_resolve') return { requestId: args.requestId, data: { sourceId: 1, path: '/synthetic/original.wav' } }
        if (command === 'lyrics_lookup') return { requestId: args.requestId, data: { lyrics, diagnostics: [] } }
        if (command === 'player_load') { loadId = Number(args.requestId); setTimeout(() => emit('ready', { durationMs: 45000 }), 0) }
        if (command === 'player_play') emit('playing', true)
        if (command === 'player_pause') emit('playing', false)
        if (command === 'player_seek') emit('positionMs', Number(args.positionMs))
        return { requestId: args.requestId, accepted: true, error: null }
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await page.getByRole('group', { name: '把光留在此刻 - Melo Studio' }).click()
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toBeVisible()
  await page.getByRole('button', { name: '歌词', exact: true }).click()
  await expect(page.getByRole('heading', { name: '把光留在此刻' })).toBeVisible()
  await expect(page.locator('.lyric-line[data-active="true"]')).toHaveCount(1)
  await expect.poll(() => page.locator('.lyric-word').first().evaluate(e => e.style.getPropertyValue('--word-progress'))).not.toBe('0.00%')
  await page.getByRole('button', { name: '暂停', exact: true }).click()
  await expect(page.getByRole('button', { name: '播放', exact: true })).toBeVisible()
  await page.evaluate(() => new Promise<void>(resolve => {
    const frame = (globalThis as unknown as { requestAnimationFrame: (callback: () => void) => void }).requestAnimationFrame
    frame(() => frame(() => resolve()))
  }))
  const paused = await page.locator('.lyric-word').evaluateAll(elements => elements.map(e => e.getAttribute('style')))
  await page.waitForTimeout(300)
  expect(await page.locator('.lyric-word').evaluateAll(elements => elements.map(e => e.getAttribute('style')))).toEqual(paused)
  const mutations = await page.locator('.lyrics-lines').evaluate(async element => {
    const host = globalThis as unknown as { MutationObserver: new (callback: (records: unknown[]) => void) => { observe: (node: unknown, options: Record<string, boolean>) => void; disconnect: () => void; takeRecords: () => unknown[] } }
    let count = 0
    const observer = new host.MutationObserver(records => { count += records.length })
    observer.observe(element, { subtree: true, attributes: true, childList: true, characterData: true })
    await new Promise(resolve => setTimeout(resolve, 300))
    count += observer.takeRecords().length; observer.disconnect()
    return count
  })
  expect(mutations).toBe(0)
  await page.screenshot({ path: 'docs/screenshots/p2-lyrics-word-fixture.png' })
  await page.getByRole('button', { name: '跳转到歌词 让旋律慢慢经过' }).click()
  await expect(page.locator('.lyric-line[aria-current="true"]')).toContainText('让旋律慢慢经过')
  const calls = await page.evaluate(() => (globalThis as unknown as { __lyricsTest: { calls: { command: string; args: Record<string, unknown> }[] } }).__lyricsTest.calls)
  expect(calls.filter(c => c.command === 'lyrics_lookup')).toHaveLength(1)
  expect(calls.find(c => c.command === 'lyrics_lookup')?.args.online).toBe(false)
  expect(calls.find(c => c.command === 'player_seek')?.args.positionMs).toBe(5000)
  expect(await page.locator('.lyrics-viewport [data-glisse-backdrop]').count()).toBe(0)
  // Expand the same lyric renderer/transport: no reload, resolve, or extra lookup.
  await page.getByRole('button', { name: '展开正在播放' }).click()
  await expect(page.getByRole('button', { name: '收起正在播放' })).toBeFocused()
  await expect(page.locator('.sidebar')).not.toBeVisible()
  await expect(page.getByRole('slider', { name: '播放进度' })).toHaveCount(1)
  await expect(page.locator('.lyric-line[aria-current="true"]')).toContainText('让旋律慢慢经过')
  await page.screenshot({ path: 'docs/screenshots/v2-now-playing-lyrics-dark.png', animations: 'disabled' })
  const expandedCalls = await page.evaluate(() => (globalThis as unknown as { __lyricsTest: { calls: { command: string }[] } }).__lyricsTest.calls)
  for (const command of ['player_load', 'library_resolve', 'lyrics_lookup']) {
    expect(expandedCalls.filter(c => c.command === command)).toHaveLength(calls.filter(c => c.command === command).length)
  }
  await page.keyboard.press('Escape')
  await expect(page.locator('.sidebar')).toBeVisible()
  await expect(page.getByRole('button', { name: '展开正在播放' })).toBeFocused()
  await page.getByRole('button', { name: '展开正在播放' }).click()
  await page.getByRole('button', { name: '外观设置' }).click()
  await page.getByRole('button', { name: '浅色', exact: true }).click()
  await page.getByRole('button', { name: '切换纯色', exact: true }).click()
  await page.getByRole('button', { name: '就这样听' }).click()
  await expect(page.getByRole('dialog')).not.toBeVisible()
  await page.getByRole('button', { name: 'Language / 语言' }).click()
  await expect(page.getByRole('button', { name: 'Lyrics', exact: true })).toBeVisible()
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  await page.setViewportSize({ width: 900, height: 600 })
  await expect(page.locator('.lyrics-album > img')).toBeInViewport()
  await expect(page.getByRole('slider', { name: 'Playback position' })).toBeInViewport()
  await page.screenshot({ path: 'docs/screenshots/v2-now-playing-lyrics-light-solid.png' })
  await page.keyboard.press('Escape')
  await page.setViewportSize({ width: 1280, height: 820 })
  await page.screenshot({ path: 'docs/screenshots/p2-lyrics-light-solid-fixture.png' })
})

test('lyrics preview shows an honest empty state without invented song lyrics', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '歌词', exact: true }).click()
  await expect(page.getByRole('heading', { name: '让旋律先说话' })).toBeVisible()
  await expect(page.getByRole('button', { name: '联网寻找歌词' })).toBeDisabled()
  await page.screenshot({ path: 'docs/screenshots/p2-lyrics-empty.png' })
})
