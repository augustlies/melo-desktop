import { expect, test } from '@playwright/test'

test('native-adapter metadata contract renders canonical search results and recovers from fallback failure (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    const calls: { command: string; requestId: number }[] = []
    Object.defineProperty(globalThis, '__searchCalls', { value: calls })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push({ command, requestId: Number(args.requestId) })
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'ytdlp_search') return {
          requestId: args.requestId,
          error: args.query === '故障' ? 'YTM HTTP 429; yt-dlp fallback: synthetic unavailable' : null,
          candidates: args.query === '故障' ? [] : [
            { id: 'MeloTest001', title: '晚风来信 · 原创测试', artist: 'Melo Studio', album: '合成测试专辑', durationMs: 182000, webpageUrl: 'https://music.youtube.com/watch?v=MeloTest001' },
            { id: 'MeloTest002', title: 'After the Rain · 原创测试', artist: 'Melo Studio', album: '合成测试专辑', durationMs: 210000, webpageUrl: 'https://music.youtube.com/watch?v=MeloTest002' },
            { id: 'MeloTest003', title: '未定的旋律 · 原创测试', artist: 'Melo Studio', album: null, durationMs: null, webpageUrl: 'https://music.youtube.com/watch?v=MeloTest003' },
          ],
        }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '搜索', exact: true }).click()
  const form = page.locator('.search-form')
  await page.getByLabel('歌曲、艺人或链接').fill('Melo Studio')
  await form.getByRole('button', { name: '搜索', exact: true }).click()
  const first = page.getByRole('group', { name: '晚风来信 · 原创测试 - Melo Studio', exact: true })
  await expect(first).toContainText('3:02')
  await expect(first).toContainText('合成测试专辑')
  await expect(page.getByRole('group', { name: '未定的旋律 · 原创测试 - Melo Studio', exact: true }).locator('.track-time')).toHaveText('—')
  await page.getByLabel('歌曲、艺人或链接').fill('故障')
  await form.getByRole('button', { name: '搜索', exact: true }).click()
  await expect(page.getByRole('alert')).toContainText('YTM HTTP 429; yt-dlp fallback: synthetic unavailable')
  await expect(first).toBeVisible()
  await page.getByLabel('歌曲、艺人或链接').fill('Melo Studio')
  await form.getByRole('button', { name: '搜索', exact: true }).click()
  await expect(page.getByRole('alert')).not.toBeAttached()
  await expect(page.locator('.track-list > .track-row')).toHaveCount(3)
  const calls = await page.evaluate(() => (globalThis as unknown as { __searchCalls: { command: string; requestId: number }[] }).__searchCalls)
  const requests = calls.filter(c => c.command === 'ytdlp_search').map(c => c.requestId)
  expect(requests).toHaveLength(3)
  expect(requests[1]).toBeGreaterThan(requests[0])
  expect(requests[2]).toBeGreaterThan(requests[1])
  expect(calls.map(c => c.command)).not.toContain('ytdlp_resolve_audio')
  expect(calls.map(c => c.command)).not.toContain('credential_status')
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
  await page.screenshot({ path: 'docs/screenshots/v2-search-fixture.png', animations: 'disabled' })
})
