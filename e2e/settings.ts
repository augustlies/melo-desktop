import { expect, type Page } from '@playwright/test'

/** Secondary controls live in one Settings sheet (sidebar footer or Ctrl/⌘+,). */
export async function openSettings(page: Page) {
  const entry = page.locator('.sidebar').getByRole('button', { name: /^(设置|Settings)$/ })
  // Now Playing hides the sidebar; the keyboard command works everywhere.
  if (await entry.isVisible()) await entry.click()
  else await page.keyboard.press('Control+,')
  await expect(page.getByRole('dialog', { name: /^(设置|Settings)$/ })).toBeVisible()
}

export async function closeSettings(page: Page) {
  await page.getByRole('dialog', { name: /^(设置|Settings)$/ }).getByRole('button', { name: /^(完成|Done)$/ }).click()
  await expect(page.getByRole('dialog', { name: /^(设置|Settings)$/ })).not.toBeVisible()
}

export async function toggleLanguage(page: Page) {
  await openSettings(page)
  const group = page.getByRole('group', { name: 'Language / 语言' })
  const english = group.getByRole('button', { name: 'English' })
  if (await english.getAttribute('aria-pressed') === 'true') await group.getByRole('button', { name: '中文' }).click()
  else await english.click()
  await closeSettings(page)
}

export async function setSolid(page: Page, solid: boolean) {
  await openSettings(page)
  const dialog = page.getByRole('dialog', { name: /^(设置|Settings)$/ })
  await dialog.getByRole('button', { name: solid ? /^(纯色模式|Solid mode)$/ : /^(液态玻璃|Liquid Glass)$/ }).click()
  await closeSettings(page)
}
