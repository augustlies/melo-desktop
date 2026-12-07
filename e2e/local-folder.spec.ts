import { test, expect, type Page } from '@playwright/test'

async function localFolderFixture(page: Page, english = false) {
  await page.addInitScript(({ english }) => {
    if (english) {
      localStorage.setItem('melo-language', 'en')
      localStorage.setItem('melo.colorTheme', 'light')
      localStorage.setItem('melo.appearance', 'solid')
    }
    let imported = false
    let nextCallback = 1
    const callbacks = new Map<number, (event: unknown) => void>()
    const handlers = new Map<string, number>()
    let rejectImport: ((reason: string) => void) | undefined
    const tracks = [
      { id: 'original-1', title: 'Sun Through the Window', artist: 'Melo Originals', album: 'At Home', durationMs: 123000, loved: false, matchStatus: 'matched' },
      { id: 'original-2', title: 'Blue Hour', artist: 'Melo Originals', album: 'At Home', durationMs: 196000, loved: true, matchStatus: 'matched' },
    ]
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (event: unknown) => void) => { const id = nextCallback++; callbacks.set(id, callback); return id },
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (command === 'plugin:event|listen') { handlers.set(String(args.event), Number(args.handler)); return args.handler }
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'metadata_restore_pending') return { requestId: args.requestId, data: null }
        if (command === 'plugin:dialog|open') return '/synthetic/Originals'
        if (command === 'library_import_local') {
          if (english) return new Promise((_, reject) => {
            rejectImport = reject
            setTimeout(() => callbacks.get(handlers.get('library:local-import')!)?.({ payload: { requestId: args.requestId, discovered: 240, processed: 48, imported: 47, skipped: 1 } }), 30)
          })
          imported = true
          return { requestId: args.requestId, data: { playlistId: 'originals', tracks: 2, skipped: 1, warnings: ['broken.mp3'] } }
        }
        if (command === 'library_import_local_cancel') {
          setTimeout(() => rejectImport?.('操作已取消；曲库未改动'), 200)
          return null
        }
        if (command === 'library_read') return { requestId: args.requestId, data: { tracks: imported ? tracks : [], playlists: imported ? [{ id: 'originals', name: 'Originals', platform: 'local', count: 2, pinned: false }] : [] } }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  }, { english })
}

test('folder summary displays playable metadata and skipped count (simulated IPC)', async ({ page }) => {
  await localFolderFixture(page)
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await page.getByRole('button', { name: '导入本地文件夹' }).click()
  await expect(page.getByText('已导入 2 首本地音乐，跳过 1 个无法读取的文件。')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Originals2' })).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByText('Sun Through the Window')).toBeVisible()
  await expect(page.getByText('Blue Hour')).toBeVisible()
  await page.screenshot({ path: 'docs/screenshots/v2-local-folder-import.png', animations: 'disabled' })
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
})

test('English compact solid folder import waits for backend cancellation (simulated IPC)', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 600 })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await localFolderFixture(page, true)
  await page.goto('/')
  await page.getByRole('button', { name: 'Library', exact: true }).click()
  await page.getByRole('button', { name: 'Import music folder' }).click()
  await expect(page.getByText('Importing local music · 48 / 240')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Import CSV / M3U' })).toBeDisabled()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  const stop = page.getByRole('button', { name: 'Stop import' })
  await stop.scrollIntoViewIfNeeded()
  await page.screenshot({ path: 'docs/screenshots/v2-local-folder-import-light-solid.png', animations: 'disabled' })
  await stop.click()
  await expect(page.getByText('Stopping import…')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Import music folder' })).toBeDisabled()
  await expect(page.getByText('Local import cancelled; your library was not changed.')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Import music folder' })).toBeEnabled()
  await expect(page.getByRole('button', { name: 'Originals2' })).toHaveCount(0)
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
})
