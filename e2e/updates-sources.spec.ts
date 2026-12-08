import { expect, test } from '@playwright/test'

test('prepared update notice, saved opt-out and private source forms with simulated IPC', async ({ page }) => {
  await page.addInitScript(() => {
    let enabled = localStorage.getItem('fixture-update-enabled') !== 'false'
    let source = false
    const calls: { command: string; args: Record<string, unknown> }[] = []
    Object.defineProperty(globalThis, '__updateSourceCalls', { value: calls })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (command !== 'selfhost_configure') calls.push({ command, args }) // No fixture password archive.
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'updater_preferences') { if (args.enabled !== null) { enabled = Boolean(args.enabled); localStorage.setItem('fixture-update-enabled', String(enabled)) }; return { requestId: args.requestId, enabled, readyVersion: null } }
        if (command === 'updater_check') return { requestId: args.requestId, enabled, readyVersion: enabled ? '9.9.9' : null }
        if (command === 'credential_status') return { requestId: args.requestId, configured: source ? ['subsonic_config'] : [] }
        if (command === 'selfhost_configure') { source = true; return { requestId: args.requestId } }
        if (command === 'selfhost_import') return { requestId: args.requestId, data: { playlistId: 'fixture', tracks: 2 } }
        if (command === 'selfhost_check') return { requestId: args.requestId }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await expect(page.getByRole('button', { name: '重启更新' })).toBeVisible()
  await page.screenshot({ path: 'docs/screenshots/p2-update-ready.png' })
  await page.getByRole('button', { name: '外观设置' }).click()
  await expect(page.getByLabel('自动下载更新')).toBeChecked()
  await page.getByLabel('自动下载更新').uncheck()
  await expect(page.getByLabel('自动下载更新')).not.toBeChecked()
  await expect(page.getByRole('button', { name: '重启更新' })).not.toBeAttached()
  await page.screenshot({ path: 'docs/screenshots/p2-update-settings.png' })
  await page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).click()
  await page.reload()
  await expect(page.getByRole('button', { name: '重启更新' })).not.toBeAttached()
  await page.getByRole('button', { name: '账号', exact: true }).click()
  const server = page.getByRole('article', { name: 'OpenSubsonic / Navidrome' })
  await server.getByLabel('服务器地址', { exact: true }).fill('https://music.example.test/')
  await server.getByLabel('用户名', { exact: true }).fill('fixture-user')
  await server.getByLabel('服务器密码', { exact: true }).fill('synthetic-fixture-only')
  await server.getByRole('button', { name: '加密保存音源' }).click()
  await expect(server.getByLabel('服务器密码', { exact: true })).toHaveValue('')
  await expect(server.getByRole('button', { name: '检查连接' })).toBeEnabled()
  await server.getByRole('button', { name: '检查连接' }).click()
  await expect(page.getByText('音源连接检查通过。')).toBeVisible()
  await server.getByLabel('搜索服务器并导入前 50 首').fill('Original Fixture')
  await server.getByRole('button', { name: '搜索并导入' }).click()
  await expect(page.getByText('已导入 2 首自建音源曲目，可到曲库播放。')).toBeVisible()
  await server.scrollIntoViewIfNeeded()
  await server.screenshot({ path: 'docs/screenshots/p2-selfhost-fixture.png' })
  await page.getByRole('button', { name: 'Language / 语言' }).click()
  await expect(server.getByRole('button', { name: 'Search and import' })).toBeVisible()
  const commands = await page.evaluate(() => (globalThis as unknown as { __updateSourceCalls: { command: string }[] }).__updateSourceCalls.map(c => c.command))
  expect(commands).not.toContain('updater_install')
  expect(commands).not.toContain('plugin:process|restart')
})

test('self-hosted search cancellation waits for completion and navigation cancels checks with simulated IPC', async ({ page }) => {
  await page.addInitScript(() => {
    let fail: ((reason: string) => void) | null = null
    let cancelled = false
    let imported = false
    const calls: string[] = []
    Object.defineProperty(globalThis, '__selfhostCancelFixture', { value: {
      calls, complete: () => { fail?.('Source request superseded'); fail = null },
    } })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        calls.push(command)
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'updater_preferences') return { requestId: args.requestId, enabled: false, readyVersion: null }
        if (command === 'credential_status') return { requestId: args.requestId, configured: ['http_source_config'] }
        if (command === 'selfhost_import') {
          if (cancelled) { imported = true; return { requestId: args.requestId, data: { playlistId: 'fixture', tracks: 1 } } }
          return new Promise((_, reject) => { fail = reject })
        }
        if (command === 'selfhost_check') return new Promise((_, reject) => { fail = reject })
        if (command === 'selfhost_cancel') {
          if (typeof args.requestId !== 'number') throw new Error('Missing cancellation request ID')
          cancelled = true
          if (imported) { fail?.('Source request superseded'); fail = null }
          return null
        }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  await page.getByRole('button', { name: '账号', exact: true }).click()
  const server = page.getByRole('article', { name: 'HTTP 自建音源' })
  await server.getByLabel('搜索服务器并导入前 50 首').fill('Original Fixture')
  const submit = server.getByRole('button', { name: '搜索并导入' })
  await submit.click()
  await expect(server.getByRole('status')).toContainText('正在访问自建音源')
  await server.getByRole('button', { name: '取消操作' }).click()
  await expect(server.getByRole('button', { name: '正在取消，请稍候…' })).toBeDisabled()
  await expect(submit).toBeDisabled()
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/v2-selfhost-cancel.png' })
  await page.getByRole('button', { name: '外观设置' }).click()
  await page.getByRole('button', { name: '浅色', exact: true }).click()
  await page.getByRole('button', { name: '就这样听' }).click()
  await expect(page.getByRole('dialog')).not.toBeVisible()
  await page.getByRole('button', { name: 'Language / 语言' }).click()
  await page.emulateMedia({ reducedMotion: 'reduce' })
  const englishServer = page.getByRole('article', { name: 'Self-hosted HTTP source' })
  await expect(englishServer.getByRole('status')).toContainText('Contacting your music server')
  await expect(englishServer.getByRole('button', { name: 'Cancelling, please wait…' })).toBeDisabled()
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/v2-selfhost-cancel-light-en.png' })
  await page.getByRole('button', { name: 'Language / 语言' }).click()
  await page.evaluate(() => (globalThis as unknown as { __selfhostCancelFixture: { complete: () => void } }).__selfhostCancelFixture.complete())
  await expect(submit).toBeEnabled()
  await expect(page.getByRole('alert')).toContainText('Source request superseded')
  await submit.click()
  await expect(page.getByRole('status')).toContainText('已导入 1 首')
  await expect(submit).toBeEnabled()
  await server.getByRole('button', { name: '检查连接' }).click()
  await page.getByRole('button', { name: '首页', exact: true }).click()
  const calls = await page.evaluate(() => (globalThis as unknown as { __selfhostCancelFixture: { calls: string[] } }).__selfhostCancelFixture.calls)
  expect(calls.filter(command => command === 'selfhost_cancel')).toHaveLength(2)
  expect(calls.filter(command => /^(player_(load|play|pause|stop|seek|queue_next)$|library_resolve$)/.test(command))).toHaveLength(0)
})
