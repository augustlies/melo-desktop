import { expect, test, type Page } from '@playwright/test'

async function fixture(page: Page, english = false, empty = false) {
  await page.addInitScript(({ english, empty }) => {
    const tracks = ['窗边的风', 'After the Rain', 'Blue Hour'].map((title, i) => ({ id: `recent-${i}`, title, artist: 'Melo Originals', album: 'At Home', durationMs: 180000, loved: i === 0, isrc: null, matchStatus: 'matched' }))
    const current = { key: tracks[0].id, libraryId: tracks[0].id, title: tracks[0].title, artist: tracks[0].artist, art: 'art-city', durationMs: 180000 }
    localStorage.setItem('melo-playback-memory', JSON.stringify({ version: 1, current, queue: [current], positionMs: 12345 }))
    if (english) { localStorage.setItem('melo-language', 'en'); localStorage.setItem('melo.colorTheme', 'light') }
    const calls: { command: string; args: Record<string, unknown> }[] = []
    Object.defineProperty(globalThis, '__recentCalls', { value: calls })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push({ command, args })
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'metadata_restore_pending') return { requestId: args.requestId, data: null }
        if (command === 'library_read') return { requestId: args.requestId, data: { tracks: args.playlist === 'recent' ? empty ? [] : [tracks[2], tracks[0]] : tracks, playlists: [] } }
        if (command === 'library_love_many') return { requestId: args.requestId, data: (args.ids as string[]).length }
        if (command === 'plugin:dialog|save') return '/tmp/recent-fixture.csv'
        if (command === 'metadata_export') return { requestId: args.requestId, data: null }
        if (command === 'library_resolve') return { requestId: args.requestId, data: { sourceId: 1, path: '/synthetic/recent.wav', stream: null } }
        if (command.startsWith('player_')) return { requestId: args.requestId, accepted: true, error: null }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  }, { english, empty })
}

test('recent navigation, likes and ordered export leave the mounted paused transport alone', async ({ page }) => {
  await fixture(page)
  await page.goto('/')
  const clock = page.getByRole('slider', { name: '播放进度' })
  await clock.evaluate(el => el.setAttribute('data-recent-clock', 'same'))
  await page.getByRole('button', { name: '最近播放', exact: true }).click()
  await expect(page.getByRole('heading', { name: '最近播放', exact: true })).toBeVisible()
  await expect(page.locator('.library-page .track-title strong')).toHaveText(['Blue Hour', '窗边的风'])
  await expect(page.locator('.playlist-tabs button[aria-pressed=true]')).toHaveText('最近播放')
  await page.locator('.content-scroll').evaluate(el => { el.scrollTop = 100 })
  await page.screenshot({ path: 'docs/screenshots/v2-recent-listening.png', animations: 'disabled' })
  await page.getByRole('button', { name: '全选当前结果', exact: true }).click()
  await page.getByRole('button', { name: '取消喜欢', exact: true }).click()
  await expect(page.getByText('已取消喜欢 2 首曲目。')).toBeVisible()
  await expect(page.locator('.library-page .track-row')).toHaveCount(2)
  await page.getByText('备份与迁移', { exact: false }).click()
  await page.getByRole('button', { name: '导出 CSV', exact: true }).click()
  await expect(page.getByText('当前列表已导出，可用 CSV / M3U 导入入口重新带入曲库。')).toBeVisible()
  await expect(clock).toHaveAttribute('data-recent-clock', 'same')
  await expect(clock).toHaveValue('12345')
  const calls = await page.evaluate(() => (globalThis as unknown as { __recentCalls: { command: string; args: Record<string, unknown> }[] }).__recentCalls)
  expect(calls.some(c => ['player_load', 'player_play', 'player_stop', 'player_seek', 'library_resolve'].includes(c.command))).toBe(false)
  expect(calls.find(c => c.command === 'metadata_export')?.args).toMatchObject({ playlist: 'recent', format: 'csv' })
  // Explicit Play selected alone changes the queue, in the displayed order.
  await page.getByRole('button', { name: '全选当前结果', exact: true }).click()
  await page.getByRole('button', { name: '播放选中', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as { __recentCalls: { command: string }[] }).__recentCalls.filter(c => c.command === 'player_load').length)).toBe(1)
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('melo-playback-memory') || '{}').queue?.map((track: { key: string }) => track.key))).toEqual(['recent-2', 'recent-0'])
})

test('recent listening stays readable at 900×600 in English light solid reduced motion', async ({ page }) => {
  await fixture(page, true)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.setViewportSize({ width: 900, height: 600 })
  await page.goto('/')
  await page.getByRole('button', { name: 'Recently played', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Recently played', exact: true })).toBeVisible()
  await expect(page.locator('.library-page .track-row')).toHaveCount(2)
  await page.locator('.content-scroll').evaluate(el => { el.scrollTop = 380 })
  await expect(page.locator('.app-shell')).toHaveAttribute('data-theme', 'light')
  expect(await page.locator('.library-page').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  await page.screenshot({ path: 'docs/screenshots/v2-recent-listening-light-solid.png', animations: 'disabled' })
})

test('recent empty state does not present preview songs as listening history', async ({ page }) => {
  await fixture(page, false, true)
  await page.goto('/')
  await page.getByRole('button', { name: '最近播放', exact: true }).click()
  await expect(page.getByText('还没有最近播放')).toBeVisible()
  await expect(page.getByRole('button', { name: '全选当前结果' })).toBeDisabled()
  await page.getByRole('button', { name: '全部音乐', exact: true }).click()
  await expect(page.locator('.library-page .track-row')).toHaveCount(3)
  await page.locator('.playlist-tabs').getByRole('button', { name: '最近播放', exact: true }).click()
  await expect(page.getByText('还没有最近播放')).toBeVisible()
})
