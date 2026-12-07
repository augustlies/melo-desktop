/// <reference lib="dom" />
import { expect, test } from '@playwright/test'

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const calls: { command: string; query?: string; requestId: number }[] = []
    Object.assign(globalThis, { __historySearchCalls: calls, __finishHistorySearch: null })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push({ command, query: String(args.query || ''), requestId: Number(args.requestId) })
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'ytdlp_search' || command === 'ytdlp_resolve') {
          const response = { requestId: args.requestId, error: args.query === 'failure' ? 'Synthetic search failure' : null,
            candidates: args.query === 'empty' ? [] : [
              { id: 'MeloTest001', title: `${args.query || '链接'} · 原创测试`, artist: 'Melo Studio', album: 'Synthetic album', durationMs: 182000, webpageUrl: 'https://music.youtube.com/watch?v=MeloTest001' },
            ],
          }
          if (args.query === 'slow') return new Promise(resolve => Object.assign(globalThis, { __finishHistorySearch: () => resolve(response) }))
          return response
        }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
})

test('history filters without network, replays with keyboard, removes, clears and stays private across restart (simulated IPC)', async ({ page }) => {
  await page.goto('/')
  await page.locator('.sidebar').getByRole('button', { name: /^(搜索|Search)$/ }).click()
  const input = page.getByRole('textbox', { name: '歌曲、艺人或链接' })
  for (const term of ['晚风来信', 'Melo Studio', '晨光合奏']) {
    await input.fill(term); await input.press('Enter')
    await expect(page.getByRole('status')).toContainText(`搜索结果 · ${term}`)
  }
  await input.fill('')
  const history = page.getByRole('list', { name: '最近搜索' })
  await expect(history.locator('li')).toHaveCount(3)
  await page.screenshot({ path: 'docs/screenshots/v2-search-history-dark.png', animations: 'disabled' })
  await input.fill('studio')
  await expect(history.locator('li')).toHaveCount(1)
  expect(await page.evaluate(() => (globalThis as unknown as { __historySearchCalls: { command: string }[] }).__historySearchCalls.filter(c => c.command === 'ytdlp_search').length)).toBe(3)
  const replay = history.getByRole('button', { name: 'Melo Studio', exact: true })
  await replay.focus(); await page.keyboard.press('Enter')
  await expect(input).toHaveValue('Melo Studio')
  await expect(history.locator('li')).toHaveCount(1)
  await page.getByRole('button', { name: '移除搜索记录 Melo Studio' }).click()
  await expect(page.getByText('没有匹配的搜索记录')).toBeVisible()
  await input.fill('https://www.youtube.com/watch?v=MeloTest001')
  await input.press('Enter')
  await expect(page.getByRole('status')).toContainText('https://www.youtube.com/watch?v=MeloTest001')
  expect(await page.evaluate(() => localStorage.getItem('melo-search-history'))).not.toContain('https:')
  await page.reload(); await page.locator('.sidebar').getByRole('button', { name: /^(搜索|Search)$/ }).click()
  await expect(history.locator('li')).toHaveCount(2)
  expect(await page.evaluate(() => (globalThis as unknown as { __historySearchCalls: { command: string }[] }).__historySearchCalls.filter(c => c.command === 'ytdlp_search' || c.command === 'ytdlp_resolve').length)).toBe(0)
  await page.getByRole('checkbox', { name: '记住搜索' }).uncheck()
  await expect(history).not.toBeAttached()
  await input.fill('not remembered'); await input.press('Enter')
  await expect(page.getByRole('status')).toContainText('not remembered')
  await page.reload(); await page.locator('.sidebar').getByRole('button', { name: /^(搜索|Search)$/ }).click()
  await expect(page.getByRole('checkbox', { name: '记住搜索' })).not.toBeChecked()
  await page.getByRole('checkbox', { name: '记住搜索' }).check()
  await input.fill('重新开始'); await input.press('Enter')
  await expect(history.locator('li')).toHaveCount(1)
  await page.getByRole('button', { name: '清空历史' }).click()
  await expect(history).not.toBeAttached()
  await page.reload(); await page.locator('.sidebar').getByRole('button', { name: /^(搜索|Search)$/ }).click()
  await expect(history).not.toBeAttached()
})

test('typing abandons stale responses, loading announces progress, errors retry and empty results are honest (simulated IPC)', async ({ page }) => {
  await page.goto('/'); await page.locator('.sidebar').getByRole('button', { name: /^(搜索|Search)$/ }).click()
  const input = page.getByRole('textbox', { name: '歌曲、艺人或链接' })
  await input.fill('slow'); await input.press('Enter')
  await expect(page.getByRole('status')).toHaveText('正在寻找你的音乐…')
  await input.fill('new intent')
  await page.evaluate(() => (globalThis as unknown as { __finishHistorySearch: () => void }).__finishHistorySearch())
  await expect(page.getByRole('status')).toHaveText('输入歌名、艺人或链接，开始探索。')
  await expect(page.locator('.track-row')).toHaveCount(0)
  await input.fill('empty'); await input.press('Enter')
  await expect(page.getByRole('status')).toContainText('0 首结果')
  await expect(page.getByText('没有找到音乐，试试更短的歌名或艺人。')).toBeVisible()
  await input.fill('failure'); await input.press('Enter')
  await expect(page.getByRole('alert')).toContainText('Synthetic search failure')
  await page.getByRole('button', { name: '重试', exact: true }).click()
  await expect(page.getByRole('alert')).toContainText('Synthetic search failure')
  const calls = await page.evaluate(() => (globalThis as unknown as { __historySearchCalls: { command: string; query: string; requestId: number }[] }).__historySearchCalls)
  const requests = calls.filter(c => c.command === 'ytdlp_search')
  expect(requests.filter(c => c.query === 'failure')).toHaveLength(2)
  expect(requests.every((c, i) => !i || c.requestId > requests[i - 1].requestId)).toBe(true)
  expect(calls.some(c => c.command === 'ytdlp_resolve_audio' || c.command === 'credential_status')).toBe(false)
  expect(await page.evaluate(() => localStorage.getItem('melo-search-history'))).not.toMatch(/slow|failure/)
})

test('compact English light solid history wraps long terms with accessible controls (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem('melo-language', 'en')
    localStorage.setItem('melo.colorTheme', 'light')
    localStorage.setItem('melo.appearance', 'solid')
    localStorage.setItem('melo-search-history', JSON.stringify({ version: 1, enabled: true, queries: [
      'An original melody with a deliberately long title '.repeat(2), 'Melo Studio', '晨光合奏',
    ] }))
  })
  await page.setViewportSize({ width: 900, height: 600 })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goto('/'); await page.locator('.sidebar').getByRole('button', { name: /^(搜索|Search)$/ }).click()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  const history = page.getByRole('list', { name: 'Recent searches' })
  await expect(history.locator('li')).toHaveCount(3)
  await expect(page.getByRole('checkbox', { name: 'Remember searches' })).toBeVisible()
  const bounds = await history.boundingBox()
  expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(900)
  await page.getByRole('textbox', { name: 'Song, artist or link' }).fill('empty')
  await page.keyboard.press('Enter')
  await expect(page.getByText('No music found. Try a shorter song title or an artist.')).toBeVisible()
  await page.getByRole('textbox', { name: 'Song, artist or link' }).fill('')
  await page.screenshot({ path: 'docs/screenshots/v2-search-history-light-solid.png', animations: 'disabled' })
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
})
