import { expect, test } from '@playwright/test'
import { toggleLanguage } from './settings.js'

test('audio normalization preference persists with accessible Chinese and English controls', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '音频设置', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '音频设置' })
  await expect(dialog).toBeVisible()
  await expect(dialog.getByRole('button', { name: '曲目响度均衡', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await dialog.getByRole('button', { name: '关闭响度均衡', exact: true }).click()
  await expect.poll(() => page.evaluate(() => localStorage.getItem('melo-normalization'))).toBe('off')
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/p2-audio-settings.png' })
  await page.reload()
  await page.getByRole('button', { name: '音频设置', exact: true }).click()
  await expect(dialog.getByRole('button', { name: '关闭响度均衡', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await page.keyboard.press('Escape')
  await toggleLanguage(page)
  await page.getByRole('button', { name: 'Audio settings', exact: true }).click()
  await expect(page.getByRole('dialog', { name: 'Audio settings' })).toBeVisible()
  await page.getByRole('button', { name: 'Track loudness normalization', exact: true }).click()
  await expect.poll(() => page.evaluate(() => localStorage.getItem('melo-normalization'))).toBe('track')
})

test('volume and mute share state between capsule and settings, survive reload, and work by keyboard at minimum size', async ({ page }) => {
  await page.goto('/')
  const capsule = page.locator('.player-bar')
  const slider = capsule.getByRole('slider', { name: '音量', exact: true })
  await slider.focus()
  await page.keyboard.press('Home')
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowRight')
  await expect(slider).toHaveValue('2')
  await capsule.getByRole('button', { name: '静音', exact: true }).click()
  await expect(capsule.getByRole('button', { name: '取消静音' })).toHaveAttribute('aria-pressed', 'true')
  await page.reload()
  await expect(slider).toHaveValue('2')
  await expect(capsule.getByRole('button', { name: '取消静音' })).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: '音频设置', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '音频设置' })
  await expect(dialog.getByText('已静音', { exact: true })).toBeVisible()
  await dialog.getByRole('button', { name: '取消静音' }).click()
  const expanded = dialog.getByRole('slider', { name: '输出音量' })
  await expanded.fill('42')
  await expect(dialog.locator('output')).toHaveText('42%')
  await expect(slider).toHaveValue('42')
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('melo-volume') || '{}'))).toEqual({ level: 42, muted: false, lastAudible: 42 })
  await page.screenshot({ path: 'docs/screenshots/v2-volume-dark.png', animations: 'disabled' })
  await page.keyboard.press('Escape')
  await toggleLanguage(page)
  await page.getByRole('button', { name: 'Audio settings', exact: true }).click()
  await expect(page.getByRole('slider', { name: 'Output volume' })).toHaveValue('42')
  await page.screenshot({ path: 'docs/screenshots/v2-volume-light.png', animations: 'disabled' })
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog', { name: 'Audio settings' })).not.toBeVisible()
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  await page.setViewportSize({ width: 900, height: 600 })
  const solidSlider = capsule.getByRole('slider', { name: 'Volume', exact: true })
  await expect(solidSlider).toHaveClass('solid-slider')
  await solidSlider.focus()
  await expect(solidSlider).toBeFocused()
  await page.keyboard.press('Home')
  await expect(solidSlider).toHaveValue('0')
  await capsule.getByRole('button', { name: 'Unmute', exact: true }).click()
  await expect(solidSlider).toHaveValue('42')
  const ranges = await capsule.locator('button, input[type=range]').evaluateAll(elements => {
    const parent = elements[0].closest('.player-bar')!.getBoundingClientRect()
    return elements.map(el => { const r = el.getBoundingClientRect(); return { left: r.left >= parent.left, right: r.right <= parent.right } })
  })
  expect(ranges.every(r => r.left && r.right)).toBe(true)
  await page.screenshot({ path: 'docs/screenshots/v2-volume-compact-solid.png', animations: 'disabled' })
})

test('volume sends ordered bounded native commands and restores mute on startup (simulated IPC)', async ({ page }) => {
  await page.addInitScript(() => {
    const calls: { requestId: number; level: number; muted: boolean }[] = []
    Object.defineProperty(globalThis, '__volumeCalls', { value: calls })
    Object.defineProperty(globalThis, '__TAURI_INTERNALS__', { value: {
      metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1,
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (command === 'plugin:event|listen') return 1
        if (command === 'library_playlists') return { requestId: args.requestId, data: [] }
        if (command === 'player_volume') {
          calls.push(args as unknown as typeof calls[number])
          await new Promise(resolve => setTimeout(resolve, 30))
          return { requestId: args.requestId, accepted: true, error: null }
        }
        return null
      },
    } })
    Object.defineProperty(globalThis, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  })
  await page.goto('/')
  const capsule = page.locator('.player-bar')
  await capsule.getByRole('slider', { name: '音量', exact: true }).fill('25')
  await capsule.getByRole('button', { name: '静音', exact: true }).click()
  const calls = () => page.evaluate(() => (globalThis as unknown as { __volumeCalls: { requestId: number; level: number; muted: boolean }[] }).__volumeCalls)
  await expect.poll(async () => (await calls()).at(-1)?.muted).toBe(true)
  const sent = await calls()
  expect(sent.at(-1)).toMatchObject({ level: 25, muted: true })
  expect(sent.every((call, i) => call.level >= 0 && call.level <= 100 && (i === 0 || call.requestId > sent[i - 1].requestId))).toBe(true)
  await page.reload()
  await expect.poll(async () => (await calls()).length).toBe(1)
  expect((await calls())[0]).toMatchObject({ level: 25, muted: true })
})
