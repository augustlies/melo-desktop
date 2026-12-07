import { expect, test } from '@playwright/test'
import { writeFileSync } from 'node:fs'

test('persistent Speed Dial, HCT worker and 2000-track contained scrolling', async ({ page }) => {
  test.setTimeout(60_000)
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await page.addInitScript(() => {
    const tracks = Array.from({ length: 2000 }, (_, index) => ({ id: `track-${index}`, title: `Long Library ${String(index + 1).padStart(4, '0')}`, artist: `Melo Studio ${index % 30}`, album: 'Synthetic acceptance', durationMs: 180000, loved: false, isrc: null, matchStatus: 'unmatched' }))
    const saved = JSON.parse(localStorage.getItem('fixture-pins') || '["one","two","three","four"]') as string[]
    const lists = ['one', 'two', 'three', 'four'].map((id, index) => ({ id, name: ['晚风来信', 'Night Drive', '海岸线', 'Quiet Hours'][index], count: 2000, platform: 'csv', pinned: saved.includes(id) }))
    const sorted = () => [...saved.map(id => ({ ...lists.find(list => list.id === id)!, pinned: true })), ...lists.filter(list => !saved.includes(list.id)).map(list => ({ ...list, pinned: false }))]
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: sorted() }
        if (command === 'library_read') return { requestId: args.requestId, data: { playlists: sorted(), tracks } }
        if (command === 'library_set_pinned') { saved.splice(0, saved.length, ...(args.ids as string[])); localStorage.setItem('fixture-pins', JSON.stringify(saved)); return { requestId: args.requestId, data: null } }
        if (command === 'metadata_restore_pending') return { requestId: args.requestId, data: null }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await expect(page.locator('.dial-card')).toHaveCount(4)
  await expect.poll(() => page.locator('.app-shell').evaluate(element => element.style.getPropertyValue('--palette-dark'))).toMatch(/^#[0-9a-f]{6}$/)
  const firstPalette = await page.locator('.app-shell').evaluate(element => element.style.getPropertyValue('--palette-dark'))
  await page.getByRole('button', { name: '下一首' }).click()
  await expect.poll(() => page.locator('.app-shell').evaluate(element => element.style.getPropertyValue('--palette-dark'))).not.toBe(firstPalette)
  await page.getByRole('button', { name: '管理固定' }).click()
  await page.getByRole('button', { name: '左移 Night Drive' }).click()
  await expect(page.locator('.dial-copy strong').first()).toHaveText('Night Drive')
  await page.getByRole('button', { name: '取消固定 海岸线' }).click()
  await expect(page.locator('.dial-card')).toHaveCount(3)
  await page.getByRole('button', { name: '海岸线', exact: true }).click()
  await expect(page.locator('.dial-copy strong').last()).toHaveText('海岸线')
  await page.reload()
  await expect(page.locator('.dial-copy strong').first()).toHaveText('Night Drive')
  await page.screenshot({ path: 'docs/screenshots/p2-speed-dial-fixture.png' })
  await page.locator('.dial-open').filter({ hasText: 'Night Drive' }).click()
  await expect(page.getByRole('button', { name: 'Night Drive2000', exact: true })).toHaveAttribute('aria-pressed', 'true')
  const list = page.locator('.virtual-track-list')
  await list.scrollIntoViewIfNeeded()
  await expect(page.getByRole('group', { name: 'Long Library 0001 - Melo Studio 0', exact: true })).toBeVisible()
  expect(await list.locator('.track-row').count()).toBeLessThan(30)
  const metrics = await list.evaluate(async element => {
    const frames: number[] = []
    const browser = element.ownerDocument.defaultView!
    const distance = element.scrollHeight - element.clientHeight
    const shell = element.ownerDocument.querySelector('.app-shell')!
    let opticsResumedFrames = 0
    let last = browser.performance.now()
    for (let index = 0; index < 120; index++) {
      await new Promise(browser.requestAnimationFrame.bind(browser))
      const now = browser.performance.now(); frames.push(now - last); last = now
      if (index > 2 && !shell.hasAttribute('data-scrolling')) opticsResumedFrames++
      // 1,680 px/s at 60 Hz, then separately test a direct jump to track 2,000.
      element.scrollTop = Math.min(distance, index * 28)
    }
    frames.sort((a, b) => a - b)
    return { tracks: 2000, frames: frames.length, p50Ms: frames[Math.floor(frames.length * .5)], p95Ms: frames[Math.floor(frames.length * .95)], maxMs: frames.at(-1), meanMs: frames.reduce((sum, frame) => sum + frame, 0) / frames.length, over50Ms: frames.filter(frame => frame > 50).length, opticsResumedFrames, filterDuringScroll: browser.getComputedStyle(element.ownerDocument.querySelector('.player-bar')!).backdropFilter, domRows: element.querySelectorAll('.track-row').length, scrollHeight: element.scrollHeight, clientHeight: element.clientHeight }
  })
  // Keep host timing evidence even if a later behavioral assertion fails.
  writeFileSync('docs/screenshots/p2-scroll-metrics.json', JSON.stringify({ backend: 'simulated IPC; actual Chromium/React/Worker', scrollStepPx: 28, ...metrics }, null, 2) + '\n')
  expect(metrics.domRows).toBeLessThan(30)
  expect(metrics.opticsResumedFrames).toBe(0)
  expect(metrics.scrollHeight).toBe(2000 * 63)
  expect(metrics.filterDuringScroll).not.toContain('url(')
  await expect(page.locator('.app-shell')).not.toHaveAttribute('data-scrolling')
  await expect.poll(() => page.locator('.player-bar').evaluate(element => element.ownerDocument.defaultView!.getComputedStyle(element).backdropFilter)).toContain('url(')
  await list.focus()
  await page.keyboard.press('End')
  await expect(page.getByRole('group', { name: 'Long Library 2000 - Melo Studio 19', exact: true })).toBeVisible()
  await expect(page.locator('.app-shell')).not.toHaveAttribute('data-scrolling')
  await expect(page.locator('.player-bar')).toBeInViewport()
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
  await page.screenshot({ path: 'docs/screenshots/p2-library-2000-fixture.png' })
  await page.getByLabel('筛选曲库').fill('Long Library 0314')
  await expect(page.getByRole('group', { name: /Long Library 0314/ })).toBeVisible()
  expect(await page.locator('.track-row').count()).toBe(1)
  expect(errors).toEqual([])
})

test('language selection persists and solid mode retains the palette with effects off', async ({ page }) => {
  await page.goto('/')
  await page.getByLabel('Language / 语言').click()
  await expect(page.getByRole('heading', { name: 'Let music slow you down.' })).toBeVisible()
  await page.reload()
  await expect(page.getByRole('button', { name: 'Home', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Solid mode' }).click()
  await expect(page.locator('.player-bar')).toHaveCSS('backdrop-filter', 'none')
  await page.screenshot({ path: 'docs/screenshots/p2-home-en-solid.png' })
  await page.getByRole('button', { name: 'Library', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Your music, right here.' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Import CSV / M3U' })).toBeDisabled()
  await page.getByRole('button', { name: 'Accounts', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Music accounts' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Authorize in browser' })).toBeDisabled()
  await page.getByRole('button', { name: 'Play queue' }).click()
  await expect(page.getByRole('dialog', { name: 'Up next' })).toBeVisible()
  await page.keyboard.press('Escape')
  await page.getByLabel('Language / 语言').click()
  await expect(page.getByRole('heading', { name: '音乐账号' })).toBeVisible()
})
