import { expect, test } from '@playwright/test'

test('library preview shows import routes without enabling native file or account access', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await expect(page.getByRole('heading', { name: '你的音乐，在这里。' })).toBeVisible()
  await expect(page.getByRole('button', { name: '导入 CSV / M3U' })).toBeDisabled()
  await expect(page.getByLabel('歌单链接')).toBeDisabled()
  await page.getByLabel('筛选曲库').fill('Tycho')
  await expect(page.getByRole('group', { name: 'A Walk - Tycho' })).toBeVisible()
  await expect(page.getByRole('group')).toHaveCount(1)
  await page.getByLabel('筛选曲库').clear()
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
  await page.screenshot({ path: 'docs/screenshots/p1-library.png' })
})

test('library import UI with an explicitly simulated IPC backend', async ({ page }) => {
  await page.addInitScript(() => {
    const tracks = [
      { id: 'one', title: '晚风来信', artist: 'Melo Studio', album: 'Quiet Hours', durationMs: 180000, loved: false, isrc: null, matchStatus: 'unmatched' },
      { id: 'two', title: 'After the Rain', artist: 'Melo Studio', album: 'Quiet Hours', durationMs: 210000, loved: true, isrc: null, matchStatus: 'matched' },
    ]
    let imported = false
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_read') return { requestId: args.requestId, data: { tracks: imported ? tracks : [], playlists: imported ? [{ id: 'list', name: 'Quiet Hours', platform: 'csv', count: 2 }] : [] } }
        if (command === 'plugin:dialog|open') return '/synthetic/Quiet Hours.csv'
        if (command === 'playlist_import_file') { imported = true; return { requestId: args.requestId, data: { playlistId: 'list', tracks: 2 } } }
        if (command === 'library_love') return { requestId: args.requestId, data: null }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await expect(page.getByRole('heading', { name: '把喜欢的音乐带过来' })).toBeVisible()
  await page.getByRole('button', { name: '导入 CSV / M3U' }).click()
  await expect(page.getByText('已保存 2 首曲目。点播时自动寻找音源。')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Quiet Hours2' })).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByRole('group', { name: '晚风来信 - Melo Studio' })).toBeVisible()
  await page.getByRole('group', { name: '晚风来信 - Melo Studio' }).getByRole('button', { name: '喜欢', exact: true }).click()
  await expect(page.getByRole('group', { name: '晚风来信 - Melo Studio' }).getByRole('button', { name: '喜欢', exact: true })).toHaveClass(/liked/)
  await page.screenshot({ path: 'docs/screenshots/p1-import-fixture.png' })
})
