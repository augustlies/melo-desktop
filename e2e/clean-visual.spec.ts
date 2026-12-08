import { expect, test } from '@playwright/test'

// Real Chromium rendering and persisted appearance; no provider/network fixtures.
test('clean dark canvas, vivid uncovered art and a glass control layer', async ({ page }) => {
  await page.goto('/')
  await expect(page.locator('.app-shell')).toHaveCSS('background-color', 'rgb(11, 11, 13)')
  await expect(page.locator('.greeting h1')).toHaveCSS('color', 'rgb(245, 245, 247)')
  expect(await page.locator('.app-shell').evaluate(element => element.ownerDocument.defaultView!.getComputedStyle(element, '::before').content)).toBe('none')
  // Artwork light is the defocused cover, faded out by a radial mask (not a gray wash).
  await expect(page.locator('.artwork-atmosphere')).toHaveCSS('filter', /blur\(/)
  expect(Number(await page.locator('.artwork-atmosphere').evaluate(element => getComputedStyle(element).opacity))).toBeLessThan(.6)
  // Control layer: the floating sidebar panel and the toolbar refract (SVG lens).
  for (const selector of ['.sidebar-panel', '.toolbar-group']) {
    await expect.poll(() => page.locator(selector).first().evaluate(element => getComputedStyle(element).backdropFilter)).toContain('url(')
  }
  // Content layer never owns a backdrop filter.
  for (const selector of ['.sidebar', '.dial-card', '.dial-cover', '.content-scroll']) {
    expect(await page.locator(selector).first().evaluate(element => element.ownerDocument.defaultView!.getComputedStyle(element).backdropFilter)).toBe('none')
  }
  await expect(page.locator('.dial-card').first()).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
  expect(await page.locator('.dial-cover').first().evaluate(element => element.ownerDocument.defaultView!.getComputedStyle(element, '::after').content)).toBe('none')
  await expect.poll(() => page.locator('.player-bar').evaluate(element => element.ownerDocument.defaultView!.getComputedStyle(element).backdropFilter)).toContain('url(')
  // The original SVG artwork is sampled through the real canvas, not CSS filters.
  const saturation = await page.locator('.app-shell').evaluate(async element => {
    const document = element.ownerDocument
    const browser = document.defaultView!
    const values: number[] = []
    for (const name of ['dusk', 'city', 'bloom', 'tide']) {
      const bitmap = new browser.Image(); bitmap.src = `/artwork/${name}.svg`; await bitmap.decode()
      const canvas = document.createElement('canvas'); canvas.width = 32; canvas.height = 32
      const context = canvas.getContext('2d')!; context.drawImage(bitmap, 0, 0, 32, 32)
      const { data } = context.getImageData(0, 0, 32, 32)
      let total = 0
      for (let i = 0; i < data.length; i += 4) {
        const max = Math.max(data[i], data[i + 1], data[i + 2]), min = Math.min(data[i], data[i + 1], data[i + 2])
        total += max ? (max - min) / max : 0
      }
      values.push(total / (32 * 32))
    }
    return values
  })
  for (const value of saturation) expect(value).toBeGreaterThan(.65)
  await page.getByRole('button', { name: /晚风收藏/ }).hover()
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-home.png' })
  await page.locator('.player-bar').screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-player-detail.png' })
  await page.getByRole('button', { name: '播放队列' }).click()
  await expect(page.getByRole('dialog', { name: '接下来播放' })).toBeVisible()
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-queue.png' })
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-library.png' })
  await page.getByRole('button', { name: '账号', exact: true }).click()
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-accounts.png' })
})

test('white canvas persists independently of glass and solid with readable dialogs and pages', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '外观设置' }).click()
  await page.getByRole('button', { name: '浅色', exact: true }).click()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  await expect(page.getByRole('button', { name: '浅色', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-appearance-light.png' })
  await page.getByRole('button', { name: '就这样听' }).click()
  await expect(page.getByRole('dialog')).not.toBeVisible()
  await expect(page.locator('.app-shell')).toHaveCSS('background-color', 'rgb(245, 245, 243)')
  await expect(page.locator('.greeting h1')).toHaveCSS('color', 'rgb(17, 17, 19)')
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-home-light.png' })
  await page.reload()
  await expect(page.locator('.app-shell')).toHaveAttribute('data-theme', 'light')
  await page.getByRole('button', { name: '纯色模式' }).click()
  await expect(page.locator('.player-bar')).toHaveCSS('backdrop-filter', 'none')
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-home-light-solid.png' })
  await page.getByRole('button', { name: '外观设置' }).click()
  await expect(page.getByRole('button', { name: '浅色', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: '深色', exact: true }).click()
  await page.getByRole('button', { name: '就这样听' }).click()
  await expect(page.getByRole('dialog')).not.toBeVisible()
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-home-solid.png' })
  await page.getByRole('button', { name: '外观设置' }).click()
  await page.getByRole('button', { name: '浅色', exact: true }).click()
  await page.getByRole('button', { name: '就这样听' }).click()
  await page.getByRole('button', { name: '曲库', exact: true }).click()
  await expect(page.locator('.playlist-import input')).toHaveCSS('color', 'rgb(17, 17, 19)')
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-library-light.png' })
  await page.getByRole('button', { name: '账号', exact: true }).click()
  await expect(page.getByLabel('Client ID')).toHaveCSS('color', 'rgb(17, 17, 19)')
  await page.screenshot({ animations: 'disabled', path: 'docs/screenshots/clean-accounts-light.png' })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.locator('.artwork-atmosphere')).toBeHidden()
  await expect(page.locator('.app-shell')).toHaveAttribute('data-theme', 'light')
  await expect(page.locator('.player-bar')).toHaveCSS('backdrop-filter', 'none')
})
