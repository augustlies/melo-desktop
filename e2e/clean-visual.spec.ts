import { expect, test } from '@playwright/test'
import { openSettings, closeSettings, setSolid } from './settings.js'

const ink = 'rgb(29, 29, 31)'

// Real Chromium rendering and persisted appearance; no provider/network fixtures.
test('white paper canvas, ink type, artwork as the only colour, glass in three places', async ({ page }) => {
  await page.goto('/')
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await expect(page.locator('.app-shell')).toHaveCSS('background-color', 'rgb(255, 255, 255)')
  await expect(page.locator('.greeting h1')).toHaveCSS('color', ink)
  // No decorative artwork glow on ordinary pages.
  await expect(page.locator('.artwork-atmosphere')).toBeHidden()
  // Glass surfaces: player bar and sidebar refract; the toolbar capsule appears once content scrolls under it.
  for (const selector of ['.player-bar', '.sidebar-panel']) {
    await expect.poll(() => page.locator(selector).evaluate(element => getComputedStyle(element).backdropFilter)).toContain('blur(22px)')
  }
  await expect(page.locator('.topbar-surface')).toHaveCSS('opacity', '0')
  await page.locator('.content-scroll').evaluate(element => { element.scrollTop = 200; element.dispatchEvent(new Event('scroll')) })
  await expect(page.locator('.topbar-surface')).toHaveCSS('opacity', '1')
  // Content layer never owns a backdrop filter, and dialogs are opaque paper.
  for (const selector of ['.sidebar', '.dial-card', '.dial-cover', '.content-scroll']) {
    expect(await page.locator(selector).first().evaluate(element => getComputedStyle(element).backdropFilter)).toBe('none')
  }
  await openSettings(page)
  await expect(page.locator('.sheet-body')).toHaveCSS('background-color', 'rgb(255, 255, 255)')
  await expect(page.locator('.sheet-body')).toHaveCSS('backdrop-filter', 'none')
  // There is no theme choice any more.
  await expect(page.getByRole('button', { name: '深色', exact: true })).toHaveCount(0)
  await closeSettings(page)
  // Nothing in the chrome uses blue or purple: sample computed colours of interface elements.
  const hues = await page.evaluate(() => {
    const out: number[] = []
    for (const element of document.querySelectorAll('.sidebar *, .topbar *, .player-bar *, .greeting *, .section-heading *')) {
      for (const value of [getComputedStyle(element).color, getComputedStyle(element).backgroundColor]) {
        const m = value.match(/rgba?\(([\d.]+), ([\d.]+), ([\d.]+)(?:, ([\d.]+))?\)/)
        if (!m || (m[4] !== undefined && Number(m[4]) === 0)) continue
        const [r, g, b] = [m[1], m[2], m[3]].map(Number)
        const max = Math.max(r, g, b), min = Math.min(r, g, b)
        if (max - min < 24) continue
        let h = max === r ? (g - b) / (max - min) : max === g ? 2 + (b - r) / (max - min) : 4 + (r - g) / (max - min)
        h = (h * 60 + 360) % 360
        out.push(h)
      }
    }
    return out
  })
  expect(hues.filter(h => h >= 200 && h <= 300)).toEqual([])
})

test('Settings controls the material; dialogs and pages stay readable in solid mode', async ({ page }) => {
  await page.goto('/')
  await openSettings(page)
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-appearance-light.png' })
  await closeSettings(page)
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-home-light.png' })
  await setSolid(page, true)
  await expect(page.locator('.player-bar')).toHaveCSS('backdrop-filter', 'none')
  await page.reload()
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-home-light-solid.png' })
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await expect(page.locator('.playlist-import input')).toHaveCSS('color', ink)
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-library-light.png' })
  await page.getByRole('button', { name: '账号', exact: true }).click()
  await expect(page.getByLabel('Client ID')).toHaveCSS('color', ink)
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-accounts-light.png' })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.locator('.artwork-atmosphere')).toBeHidden()
  await expect(page.locator('.player-bar')).toHaveCSS('backdrop-filter', 'none')
})
