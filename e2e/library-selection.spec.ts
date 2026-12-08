import { expect, test, type Page } from '@playwright/test'

async function libraryFixture(page: Page, count = 3, english = false) {
  await page.addInitScript(({ count, english }) => {
    const tracks = Array.from({ length: count }, (_, i) => ({ id: `selection-${i}`, title: `Original ${String(i + 1).padStart(4, '0')} · 晚风来信`, artist: 'Melo Studio', album: 'Original fixtures', durationMs: 45000, loved: false, isrc: null, matchStatus: 'matched' }))
    const current = { key: tracks[0].id, libraryId: tracks[0].id, title: tracks[0].title, artist: tracks[0].artist, art: 'art-city', durationMs: 45000 }
    localStorage.setItem('melo-playback-memory', JSON.stringify({ version: 1, current, queue: [current], positionMs: 12345 }))
    if (english) { localStorage.setItem('melo-language', 'en'); localStorage.setItem('melo.colorTheme', 'light') }
    const calls: { command: string; args: Record<string, unknown> }[] = []
    Object.defineProperty(globalThis, '__selectionCalls', { value: calls })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push({ command, args })
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'metadata_restore_pending') return { requestId: args.requestId, data: null }
        if (command === 'library_read') return { requestId: args.requestId, data: { tracks: args.playlist === 'loved' ? tracks.filter(t => t.loved) : tracks, playlists: [] } }
        if (command === 'library_love_many') {
          const ids = args.ids as string[]
          tracks.forEach(track => { if (ids.includes(track.id)) track.loved = args.loved as boolean })
          return { requestId: args.requestId, data: ids.length }
        }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  }, { count, english })
}

test('batch likes preserve paused playback and favorites update without playing', async ({ page }) => {
  await libraryFixture(page)
  await page.goto('/')
  const position = page.getByRole('slider', { name: '播放进度' })
  await position.evaluate(el => el.setAttribute('data-selection-clock', 'same'))
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  const actions = page.getByRole('group', { name: '曲库批量操作' })
  await actions.getByRole('button', { name: '全选当前结果' }).click()
  await expect(actions.getByText('已选 3 首')).toBeVisible()
  await page.locator('.content-scroll').evaluate(el => { el.scrollTop = 220 })
  await page.screenshot({ path: 'docs/screenshots/v2-library-batch-actions.png', animations: 'disabled' })
  await actions.getByRole('button', { name: '批量喜欢' }).click()
  await expect(page.getByText('已喜欢 3 首曲目。')).toBeVisible()
  await expect(page.getByRole('button', { name: '喜欢当前歌曲' })).toHaveClass(/liked/)
  await expect(position).toHaveValue('12345')
  await expect(position).toHaveAttribute('data-selection-clock', 'same')
  const calls = await page.evaluate(() => (globalThis as unknown as { __selectionCalls: { command: string; args: Record<string, unknown> }[] }).__selectionCalls)
  const batch = calls.filter(c => c.command === 'library_love_many')
  expect(batch).toHaveLength(1)
  expect(batch[0].args.ids).toEqual(['selection-0', 'selection-1', 'selection-2'])
  expect(calls.some(c => ['player_load', 'library_resolve', 'player_play', 'player_seek', 'player_stop'].includes(c.command))).toBe(false)
  await page.getByRole('button', { name: '我喜欢的', exact: true }).click()
  await actions.getByRole('button', { name: '全选当前结果' }).click()
  await actions.getByRole('button', { name: '取消喜欢', exact: true }).click()
  await expect(page.locator('.library-page .track-row')).toHaveCount(0)
  await expect(page.getByRole('button', { name: '喜欢当前歌曲' })).not.toHaveClass(/liked/)
  await expect(position).toHaveValue('12345')
})

test('2,001-track selection stays bounded and accessible in compact English light solid mode', async ({ page }) => {
  await libraryFixture(page, 2001, true)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.setViewportSize({ width: 900, height: 600 })
  await page.goto('/')
  await page.getByRole('button', { name: 'Library', exact: true }).click()
  const actions = page.getByRole('group', { name: 'Library selection actions' })
  await actions.getByRole('button', { name: 'Select first 2,000' }).click()
  await expect(actions.getByText('2000 selected')).toBeVisible()
  expect(await page.locator('.library-page .track-row').count()).toBeLessThan(25)
  const list = page.getByLabel('Track list', { exact: true })
  await list.focus(); await page.keyboard.press('End')
  const last = page.getByRole('checkbox', { name: 'Select Original 2001 · 晚风来信', exact: true })
  await expect(last).toBeVisible(); await expect(last).toBeDisabled()
  await actions.scrollIntoViewIfNeeded()
  expect(await page.locator('.library-page').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  expect(await page.locator('.virtual-track-list [data-glisse-backdrop]').count()).toBe(0)
  await page.screenshot({ path: 'docs/screenshots/v2-library-batch-actions-light-solid.png', animations: 'disabled' })
  await actions.getByRole('button', { name: 'Like selected', exact: true }).click()
  await expect(page.getByText('Liked 2000 tracks.')).toBeVisible()
  await expect(last).toBeEnabled()
  await page.getByRole('textbox', { name: 'Filter library' }).fill('Original 2001')
  await page.getByRole('checkbox', { name: 'Select Original 2001 · 晚风来信', exact: true }).check()
  await page.getByRole('textbox', { name: 'Filter library' }).fill('Original 0001')
  await expect(page.getByRole('checkbox', { name: 'Select Original 0001 · 晚风来信', exact: true })).not.toBeChecked()
  await expect(actions.getByRole('button', { name: 'Like selected', exact: true })).toHaveCount(0)
})
