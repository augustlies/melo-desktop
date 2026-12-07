import { expect, test } from '@playwright/test'

test('mini player shares the mounted transport and restores the page, paused position and focus', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '搜索', exact: true }).click()
  await page.getByRole('textbox').fill('Keep my search')
  await page.getByRole('button', { name: '暂停', exact: true }).click()
  const timeline = page.getByRole('slider', { name: '播放进度' })
  await timeline.fill('12345')
  await timeline.evaluate(el => { el.setAttribute('data-original-transport', 'yes') })
  await page.getByRole('button', { name: '迷你播放器', exact: true }).click()
  await expect(page.locator('.mini-player')).toBeVisible()
  await page.setViewportSize({ width: 420, height: 260 })
  await expect(page.locator('.topbar').getByRole('button', { name: '返回完整窗口' })).toBeFocused()
  for (const name of ['上一首', '下一首', '播放队列', '静音', '音频设置']) {
    await expect(page.getByRole('button', { name, exact: true })).toBeInViewport()
  }
  await expect(timeline).toHaveAttribute('data-original-transport', 'yes')
  await expect(timeline).toHaveValue('12345')
  await expect(page.getByRole('button', { name: '窗口置顶' })).toBeDisabled() // browser preview
  expect(await page.locator('body').evaluate(el => el.scrollWidth <= innerWidth)).toBe(true)
  await page.screenshot({ path: 'docs/screenshots/v2-mini-player.png', animations: 'disabled' })
  await timeline.fill('15000')
  await page.keyboard.press('Escape')
  await page.setViewportSize({ width: 1280, height: 820 })
  await expect(page.getByRole('textbox')).toHaveValue('Keep my search')
  await expect(page.getByRole('button', { name: '迷你播放器', exact: true })).toBeFocused()
  await expect(timeline).toHaveValue('15000')
  await expect(timeline).toHaveAttribute('data-original-transport', 'yes')
  await expect(page.getByRole('button', { name: '播放', exact: true })).toBeVisible()
  // Search must regain focus even when it was already the originating page:
  // its hidden input becomes focusable after the asynchronous window restore.
  await page.getByRole('button', { name: '迷你播放器', exact: true }).click()
  await page.setViewportSize({ width: 420, height: 260 })
  await page.locator('.mini-brand').click()
  await page.keyboard.press('Control+k')
  await expect(page.locator('.mini-player')).toHaveCount(0)
  await page.setViewportSize({ width: 1280, height: 820 })
  await expect(page.getByRole('textbox')).toBeFocused()
  await expect(page.getByRole('textbox')).toHaveValue('Keep my search')
})

test('mini player switches tracks, restores full size before dialogs and returns to Now Playing', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '展开正在播放' }).click()
  await page.getByRole('button', { name: '迷你播放器', exact: true }).click()
  await page.setViewportSize({ width: 420, height: 260 })
  await page.getByRole('button', { name: '下一首' }).click()
  await expect(page.locator('.now-copy strong')).toHaveText('Sweet Disposition')
  await page.getByRole('button', { name: '暂停', exact: true }).click()
  await page.getByRole('button', { name: '喜欢当前歌曲' }).click()
  await page.getByRole('button', { name: '播放队列', exact: true }).click()
  await page.setViewportSize({ width: 900, height: 600 })
  await expect(page.locator('.mini-player')).toHaveCount(0)
  const dialog = page.getByRole('dialog', { name: '接下来播放' })
  await expect(dialog).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(dialog).not.toBeVisible()
  await expect(page.getByRole('button', { name: '收起正在播放' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Sweet Disposition' })).toBeVisible()
  await expect(page.getByRole('button', { name: '喜欢当前歌曲' })).toHaveClass(/liked/)
})

test('light solid mini player fits long bilingual metadata and all controls with reduced motion', async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem('melo.colorTheme', 'light')
    localStorage.setItem('melo-language', 'en')
    const current = { key: 'mini-fixture', libraryId: 'mini-fixture', title: '晚风里的一首很长的原创歌名 · A very long original title for this quiet evening', artist: 'Melo Studio · An artist with a long name', art: 'art-city', durationMs: 45000 }
    localStorage.setItem('melo-playback-memory', JSON.stringify({ version: 1, current, queue: [current], positionMs: 12345 }))
  })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goto('/')
  await page.getByRole('button', { name: 'Mini player', exact: true }).click()
  await page.setViewportSize({ width: 420, height: 260 })
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toHaveClass(/solid-play-button/)
  await expect(page.getByRole('slider', { name: 'Playback position' })).toBeInViewport()
  await expect(page.getByRole('button', { name: 'Audio settings' })).toBeInViewport()
  expect(await page.locator('.now-copy').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  expect(await page.locator('body').evaluate(el => el.scrollWidth <= innerWidth && el.scrollHeight <= innerHeight)).toBe(true)
  await page.screenshot({ path: 'docs/screenshots/v2-mini-player-light-solid.png', animations: 'disabled' })
})

test('simulated Windows decoration clearance fits mini controls and window IPC never loads audio', async ({ page }) => {
  await page.addInitScript(() => {
    const calls: string[] = []
    Object.defineProperty(globalThis, '__miniWindowCalls', { value: calls })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push(command)
        if (command === 'window_decoration_ready') return 'custom'
        if (command === 'plugin:window|inner_size') return calls.includes('plugin:window|set_size') ? { width: 420, height: 260 } : { width: 1280, height: 820 }
        if (command === 'plugin:window|scale_factor') return 1
        if (command === 'plugin:window|outer_position') return { x: 120, y: 90 }
        if (command === 'plugin:window|is_maximized' || command === 'plugin:window|is_fullscreen' || command === 'plugin:window|is_always_on_top') return false
        if (command === 'plugin:window|is_resizable') return true
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '迷你播放器', exact: true }).click()
  await page.setViewportSize({ width: 420, height: 260 })
  // An empty spacer has zero height; its width reserves the native hit area.
  await expect(page.locator('.native-window-clearance')).toHaveCSS('width', '174px')
  const clearance = await page.locator('.native-window-clearance').evaluate(el => ({ x: el.getBoundingClientRect().x, width: el.getBoundingClientRect().width }))
  const restore = await page.locator('.topbar').getByRole('button', { name: '返回完整窗口' }).boundingBox()
  expect(clearance!.width).toBe(174)
  expect(restore!.x + restore!.width).toBeLessThanOrEqual(clearance!.x)
  await expect(page.getByRole('button', { name: '窗口置顶' })).toBeInViewport()
  await page.getByRole('button', { name: '窗口置顶' }).click()
  await expect(page.getByRole('button', { name: '窗口置顶' })).toHaveAttribute('aria-pressed', 'true')
  await page.locator('.topbar').getByRole('button', { name: '返回完整窗口' }).click()
  await expect(page.locator('.mini-player')).toHaveCount(0)
  const calls = await page.evaluate(() => (globalThis as unknown as { __miniWindowCalls: string[] }).__miniWindowCalls)
  expect(calls).toContain('plugin:window|set_always_on_top')
  expect(calls).toContain('plugin:window|set_position')
  expect(calls.filter(command => /^player_(load|play|seek|stop)/.test(command))).toEqual([])
})

test('returning from mini retains the mounted library filter and list', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  const filter = page.getByRole('textbox', { name: '筛选曲库' })
  await filter.fill('Tycho')
  await expect(page.getByRole('group', { name: 'A Walk - Tycho' })).toBeVisible()
  await page.getByRole('button', { name: '迷你播放器', exact: true }).click()
  await page.setViewportSize({ width: 420, height: 260 })
  await expect(filter).not.toBeVisible()
  await page.keyboard.press('Escape')
  await page.setViewportSize({ width: 900, height: 600 })
  await expect(filter).toHaveValue('Tycho')
  await expect(page.getByRole('group', { name: 'A Walk - Tycho' })).toBeVisible()
  await expect(page.getByRole('group', { name: / - / })).toHaveCount(1)
})
