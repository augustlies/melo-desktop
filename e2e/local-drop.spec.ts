import { expect, test } from '@playwright/test'

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>()
    const listeners: { event: string; handler: number }[] = []
    const imports: string[][] = []
    const playerCalls: string[] = []
    let sequence = 0, imported = false
    let complete: () => void = () => {}
    const tracks = [
      { id: 'drop1', title: 'Blue Hour', artist: 'Melo Studio', album: 'Original fixtures', durationMs: 180000, loved: false, matchStatus: 'matched' },
      { id: 'drop2', title: '窗边的风', artist: 'Melo Studio', album: 'Original fixtures', durationMs: 120000, loved: true, matchStatus: 'matched' },
    ]
    Object.assign(globalThis, { __meloDrop: {
      imports, playerCalls, finish: () => complete(),
      emit: (type: string, paths: string[] = []) => {
        for (const listener of listeners.filter(listener => listener.event === `tauri://drag-${type}`)) {
          callbacks.get(listener.handler)?.({ event: listener.event, id: listener.handler, payload: { paths } })
        }
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: (callback: (event: unknown) => void) => { callbacks.set(++sequence, callback); return sequence },
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (command === 'plugin:event|listen') { listeners.push({ event: String(args.event), handler: Number(args.handler) }); return args.handler }
        if (/^player_(load|play|stop|seek|queue_next)$/.test(command)) playerCalls.push(command)
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'library_read') return { requestId: args.requestId, data: { tracks: imported ? tracks : [], playlists: imported ? [{ id: 'dropped', name: 'Blue Hour', platform: 'local', count: 2 }] : [] } }
        if (command === 'library_import_local') {
          imports.push(args.files as string[])
          return new Promise(resolve => { complete = () => { imported = true; resolve({ requestId: args.requestId, data: { playlistId: 'dropped', tracks: 2, skipped: 1, warnings: ['broken.mp3'] } }) } })
        }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
})

type DropFixture = { __meloDrop: { emit: (type: string, paths?: string[]) => void; finish: () => void; imports: string[][]; playerCalls: string[] } }

test('native file drop UI with simulated IPC imports once and keeps transport mounted', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await expect(page.getByRole('heading', { name: '把喜欢的音乐带过来' })).toBeVisible()
  const timeline = await page.getByRole('slider', { name: '播放进度' }).elementHandle()
  await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.emit('enter'))
  await expect(page.getByText('松开，带入你的音乐')).toBeVisible()
  await page.screenshot({ path: 'docs/screenshots/v2-local-drop-hover.png' })
  await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.emit('leave'))
  await expect(page.getByText('松开，带入你的音乐')).not.toBeAttached()
  await page.evaluate(() => {
    const drop = (globalThis as unknown as DropFixture).__meloDrop
    drop.emit('drop', ['/synthetic/蓝色 时刻', '/synthetic/one.wav'])
    drop.emit('drop', ['/synthetic/late.wav'])
  })
  await expect(page.getByRole('button', { name: '导入本地文件夹' })).toBeDisabled()
  expect(await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.imports)).toEqual([['/synthetic/蓝色 时刻', '/synthetic/one.wav']])
  await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.finish())
  await expect(page.getByText('已导入 2 首本地音乐，跳过 1 个无法读取的文件。')).toBeVisible()
  await expect(page.getByRole('group', { name: 'Blue Hour - Melo Studio' })).toBeVisible()
  expect(await timeline?.evaluate(element => element.isConnected)).toBe(true)
  expect(await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.playerCalls)).toEqual([])
  await page.screenshot({ path: 'docs/screenshots/v2-local-drop-imported.png' })
  // An old listener must not import after navigating out of Library.
  await page.getByRole('button', { name: '首页', exact: true }).click()
  await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.emit('drop', ['/synthetic/late.wav']))
  expect(await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.imports.length)).toBe(1)
})

test('English compact light solid drop UI respects native dialogs and blocks browser URL drops', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 600 })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.addInitScript(() => {
    localStorage.setItem('melo-language', 'en')
    localStorage.setItem('melo.colorTheme', 'light')
    localStorage.setItem('melo.appearance', 'solid')
  })
  await page.goto('/')
  await page.getByRole('button', { name: 'Library', exact: true }).click()
  await expect(page.getByText('Drop music files or folders into your library.')).toBeVisible()
  await page.getByRole('button', { name: 'Audio settings' }).click()
  await expect(page.getByRole('dialog')).toBeVisible()
  await page.evaluate(() => {
    const drop = (globalThis as unknown as DropFixture).__meloDrop
    drop.emit('enter'); drop.emit('drop', ['/synthetic/blocked.wav'])
  })
  expect(await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.imports)).toEqual([])
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).not.toBeVisible()
  await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.emit('enter'))
  await expect(page.getByText('Drop to bring your music in')).toBeVisible()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  const overlay = await page.locator('.library-drop-overlay').boundingBox()
  const sidebar = await page.locator('.sidebar').boundingBox()
  expect(overlay && sidebar && overlay.x >= sidebar.x + sidebar.width && overlay.x + overlay.width <= 900).toBeTruthy()
  await page.screenshot({ path: 'docs/screenshots/v2-local-drop-light-solid.png' })
  await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.emit('leave'))
  await page.locator('.library-page').evaluate(element => {
    const dataTransfer = new DataTransfer()
    dataTransfer.setData('text/uri-list', 'https://example.test/music.wav')
    element.dispatchEvent(new DragEvent('drop', { dataTransfer, bubbles: true, cancelable: true }))
  })
  expect(await page.evaluate(() => (globalThis as unknown as DropFixture).__meloDrop.imports)).toEqual([])
  expect(page.url()).toBe(new URL('/', test.info().project.use.baseURL).href)
})
