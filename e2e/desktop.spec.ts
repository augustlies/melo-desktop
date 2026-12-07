import { expect, test } from '@playwright/test'

test('library preview shows import routes without enabling native file or account access', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await expect(page.getByRole('heading', { name: '你的音乐，在这里。' })).toBeVisible()
  await expect(page.getByRole('button', { name: '导入 CSV / M3U' })).toBeDisabled()
  await expect(page.getByLabel('歌单链接')).toBeDisabled()
  await page.getByLabel('筛选曲库').fill('Tycho')
  await expect(page.getByRole('group', { name: 'A Walk - Tycho' })).toBeVisible()
  await expect(page.getByRole('group', { name: / - / })).toHaveCount(1)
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
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'metadata_restore_pending') return { requestId: args.requestId, data: null }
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

test('recommendation preview keeps network access explicit and offers the local DJ handoff', async ({ page }) => {
  await page.goto('/')
  await expect(page.getByRole('heading', { name: '下一首，刚刚好。' })).toBeVisible()
  await expect(page.getByRole('button', { name: '为我选一组' })).toBeDisabled()
  await expect(page.getByLabel('从 ListenBrainz 发现新歌')).not.toBeChecked()
  await expect(page.getByLabel('从 ListenBrainz 发现新歌')).toBeDisabled()
  await page.getByText('心情点歌 · 可选 JSON 接口', { exact: true }).click()
  await expect(page.getByLabel('DJ JSON 曲单')).toBeDisabled()
  await page.locator('.recommendations').screenshot({ path: 'docs/screenshots/p1-recommendations-preview.png' })
})

test('recommendation actions with a simulated IPC queue preserve origins and bans', async ({ page }) => {
  await page.addInitScript(() => {
    const calls: string[] = []
    Object.defineProperty(globalThis, '__meloRecCalls', { value: calls })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push(command)
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'recommendations_generate') return { requestId: args.requestId, data: { items: Array.from({ length: 30 }, (_, i) => ({ track: { id: `rec-${i}`, title: ['晚风来信', 'After the Rain', 'Quiet Hours'][i % 3] + ` ${i + 1}`, artist: `Melo Studio ${i + 1}`, album: 'Original fixtures', durationMs: 180000 + i * 1000, isrc: null, loved: i % 4 === 0, matchStatus: 'unmatched' }, bucket: [2, 5, 8].includes(i % 10) ? 'explore' : 'safe', reason: 'Synthetic recommendation' })), notice: '已准备 30 首 · 70% 稳妥 / 30% 探索。模拟数据用于界面验收。' } }
        if (command === 'library_resolve') return { requestId: args.requestId, data: { sourceId: 1, path: '/synthetic/tone.flac', stream: null } }
        if (command === 'recommendations_ban') {
          const state = globalThis as unknown as { __meloDelayBan?: boolean; __meloResolveBan?: () => void }
          if (state.__meloDelayBan) return new Promise(resolve => { state.__meloResolveBan = () => resolve({ requestId: args.requestId, data: null }) })
          return { requestId: args.requestId, data: null }
        }
        if (command === 'player_load') { calls.push(JSON.stringify(args.context)); return { requestId: args.requestId, accepted: true, error: null } }
        if (command === 'player_stop') return { requestId: args.requestId, accepted: true, error: null }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '为我选一组' }).click()
  await expect(page.getByText('本组 30 首 · 稳妥 21 / 探索 9')).toBeVisible()
  await page.getByRole('button', { name: '听这一组' }).click()
  await expect.poll(() => page.evaluate(() => (globalThis as unknown as { __meloRecCalls: string[] }).__meloRecCalls)).toContain('{"trackId":"rec-0","origin":"rec_safe"}')
  await page.getByRole('button', { name: '不再推荐 晚风来信 1', exact: true }).click()
  await expect(page.getByRole('group', { name: '晚风来信 1 - Melo Studio 1', exact: true })).not.toBeAttached()
  await expect(page.getByText('已永久屏蔽这首歌。可换一组重新编排队列。')).toBeVisible()
  // A slow ban must not replace a newer manual selection with the old queue's next song.
  await page.evaluate(() => { (globalThis as unknown as { __meloDelayBan: boolean }).__meloDelayBan = true })
  await page.getByRole('button', { name: '不再推荐 After the Rain 2', exact: true }).click()
  await page.getByRole('group', { name: 'After the Rain 5 - Melo Studio 5', exact: true }).click()
  await expect(page.locator('.now-copy strong')).toHaveText('After the Rain 5')
  await page.evaluate(() => { (globalThis as unknown as { __meloResolveBan: () => void }).__meloResolveBan() })
  await expect(page.getByRole('group', { name: 'After the Rain 2 - Melo Studio 2', exact: true })).not.toBeAttached()
  await expect(page.locator('.now-copy strong')).toHaveText('After the Rain 5')
  await page.locator('.content-scroll').evaluate(element => { element.scrollTop = 450 })
  await page.screenshot({ path: 'docs/screenshots/p1-recommendations-fixture.png' })
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
})

test('metadata export and checked restore confirmation with an explicitly simulated backend', async ({ page }) => {
  await page.addInitScript(() => {
    const summary = { tracks: 32, playlists: 2, loved: 21, banned: 1, history: 105, sha256: 'verified-digest' }
    const calls: { command: string; args: Record<string, unknown> }[] = []
    Object.defineProperty(globalThis, '__meloBackupCalls', { value: calls })
    let pending: typeof summary | null = null
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push({ command, args })
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'library_read') return { requestId: args.requestId, data: { tracks: [], playlists: [{ id: 'list', name: 'Night Drive', platform: 'local', count: 32 }] } }
        if (command === 'metadata_restore_pending') { if (args.cancel) pending = null; return { requestId: args.requestId, data: pending } }
        if (command === 'plugin:dialog|save') return '/synthetic/playlist.csv'
        if (command === 'plugin:dialog|open') return '/synthetic/library.json'
        if (command === 'metadata_inspect') return { requestId: args.requestId, data: summary }
        if (command === 'metadata_restore_stage') { pending = summary; return { requestId: args.requestId, data: summary } }
        if (command === 'metadata_export') return { requestId: args.requestId, data: null }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await page.getByText('备份与迁移', { exact: false }).first().click()
  await page.getByRole('button', { name: 'Night Drive32' }).click()
  await page.getByRole('button', { name: '导出 CSV' }).click()
  await expect(page.getByText('当前列表已导出，可用 CSV / M3U 导入入口重新带入曲库。')).toBeVisible()
  const calls = () => page.evaluate(() => (globalThis as unknown as { __meloBackupCalls: { command: string; args: Record<string, unknown> }[] }).__meloBackupCalls)
  expect((await calls()).find(c => c.command === 'metadata_export')?.args).toMatchObject({ playlist: 'list', format: 'csv' })
  await page.getByRole('button', { name: '从 JSON 恢复' }).click()
  const dialog = page.getByRole('dialog', { name: '恢复你的音乐收藏' })
  await expect(dialog).toBeVisible()
  await expect(dialog.getByText('105', { exact: true })).toBeVisible()
  expect((await calls()).filter(c => c.command === 'metadata_restore_stage')).toHaveLength(0)
  await page.screenshot({ path: 'docs/screenshots/p1-portability-confirm-fixture.png' })
  await dialog.getByRole('button', { name: '保留当前曲库' }).click()
  await page.getByRole('button', { name: '从 JSON 恢复' }).click()
  await dialog.getByRole('button', { name: '确认下次启动恢复' }).click()
  await expect(page.getByText('恢复已准备好 · 32 首 / 2 个歌单')).toBeVisible()
  expect((await calls()).find(c => c.command === 'metadata_restore_stage')?.args).toMatchObject({ sha256: 'verified-digest' })
  await page.getByRole('button', { name: '取消待恢复备份' }).click()
  await expect(page.getByText('已取消恢复，当前曲库保留。')).toBeVisible()
  await page.screenshot({ path: 'docs/screenshots/p1-portability-fixture.png' })
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
})

test('local folder import keeps metadata-only progress and reports skipped files (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    let imported = false
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'metadata_restore_pending') return { requestId: args.requestId, data: null }
        if (command === 'plugin:dialog|open') return '/synthetic/Originals'
        if (command === 'library_import_local') { imported = true; return { requestId: args.requestId, data: { playlistId: 'local', tracks: 23, skipped: 1, warnings: ['bad.mp3'] } } }
        if (command === 'library_read') return { requestId: args.requestId, data: imported ? { tracks: [], playlists: [{ id: 'local', name: 'Originals', platform: 'local', count: 23, pinned: false }] } : { tracks: [], playlists: [] } }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await page.getByRole('button', { name: '导入本地文件夹' }).click()
  await expect(page.getByText('已导入 23 首本地音乐，跳过 1 个无法读取的文件')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Originals23' })).toBeVisible()
  await page.screenshot({ path: 'docs/screenshots/v2-local-folder-import.png', animations: 'disabled' })
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
})
